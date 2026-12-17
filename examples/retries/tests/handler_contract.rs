//! Exercise both Python adapters and the Rust decoder with the same runner replies.
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Duration;

use modal_rust::{sdk::ModalClient, Error, RunnerError};
use modal_rust_testkit::prelude::generic_result::GenericStatus;
use modal_rust_testkit::prelude::*;
use serde_json::json;

const TAG: &str = "modal-rust:function-error:v1:";
const LIMIT: usize = 2 * 1024 * 1024;

// Replace only the runner process. The real handler decides whether to return
// data or raise an exception, whose repr is the value Modal sends to Rust.
fn adapter(mode: &str, reply: &str, raises: bool) -> String {
    let path = format!("../../crates/modal-rust/src/{mode}/wrapper.py");
    let mut child = Command::new("python3")
        .args(["-I", "-B", "-c", r#"
import base64, os, runpy, sys
os.environ["MODAL_RUST_RUN_CONFIG_JSON_B64"] = base64.b64encode(b'{"package":"example-retries"}').decode()
os.environ["MODAL_RUST_SNAPSHOT_PRIME"] = "0"
handler = runpy.run_path(sys.argv[1])["handler"]
handler.__globals__["_dispatch"] = lambda *_: sys.stdin.buffer.read().decode()
try:
    result = handler("fetch", "{}")
except Exception as error:
    assert sys.argv[2] == "true"
    result = repr(error)
else:
    assert sys.argv[2] == "false"
sys.stdout.buffer.write(result.encode())
"#, &path, &raises.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(reply.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{mode}");
    String::from_utf8(output.stdout).unwrap()
}

async fn decode(exception: String) -> RunnerError {
    let mock = MockModal::builder()
        .on_function_get_outputs(move |_| {
            Ok(FunctionGetOutputsResponse {
                outputs: vec![FunctionGetOutputsItem {
                    result: Some(GenericResult {
                        status: GenericStatus::Failure as i32,
                        exception: exception.clone(),
                        ..Default::default()
                    }),
                    ..Default::default()
                }],
                ..Default::default()
            })
        })
        .start()
        .await
        .unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let result = client
        .get_by_call_raw("fc-1", 0, Duration::from_secs(5))
        .await;
    match result.map_err(Error::from) {
        Err(Error::Runner(err)) => err,
        _ => panic!("expected a structured runner error"),
    }
}

#[tokio::test]
async fn both_adapters_preserve_errors_until_the_tagged_byte_limit() {
    let message = "é".repeat(1025);
    let envelope = |padding: &str| {
        json!({"ok":false, "error":{
            "kind":"function_error", "message":message, "backtrace":"trace",
            "details":{"resource":"db", "padding":padding}
        }})
        .to_string()
    };
    let size = LIMIT - TAG.len() - envelope("").len();
    for mode in ["remote", "deploy"] {
        for bytes in [size - 1, size, size + 1] {
            let raw = envelope(&"x".repeat(bytes));
            let exception = adapter(mode, &raw, true);
            assert!(exception.len() < LIMIT);
            let shortened = bytes >= size;
            if shortened {
                let body: serde_json::Value =
                    serde_json::from_str(exception.strip_prefix(TAG).unwrap()).unwrap();
                assert_eq!(body["error"]["backtrace"], "");
            } else {
                assert!(exception.strip_prefix(TAG) == Some(&raw));
            }
            let RunnerError::Function {
                message: received,
                details,
            } = decode(exception).await
            else {
                panic!("expected a function error")
            };
            if shortened {
                assert_eq!(
                    received,
                    format!(
                        "{} [error exceeded 2 MiB, details omitted]",
                        "é".repeat(1024)
                    )
                );
                assert!(details.is_none());
            } else {
                assert_eq!(received, message);
                let details = details.unwrap();
                assert_eq!(details["resource"], "db");
                assert_eq!(details["padding"].as_str().unwrap().len(), bytes);
            }
        }
    }
}

#[test]
fn only_function_errors_raise() {
    for mode in ["remote", "deploy"] {
        let success = json!({"ok":true, "value":"function_error"}).to_string();
        assert_eq!(adapter(mode, &success, false), success);
        for kind in [
            "panic",
            "decode_error",
            "encode_error",
            "unknown_entrypoint",
        ] {
            let error =
                json!({"ok":false, "error":{"kind":kind,"message":"function_error"}}).to_string();
            assert_eq!(adapter(mode, &error, false), error);
        }
    }
}
