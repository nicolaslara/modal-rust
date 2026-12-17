//! Run the registered handler at every simulated worker attempt. Only the
//! control plane and the Python adapter's result encoding are mocked here.

use std::sync::atomic::{AtomicU32, Ordering};

use example_retries::{Payload, Request};
use modal_rust::{sdk::codec, App, Error, HandlerFn, RemoteConfig, RunnerError};
use modal_rust_testkit::prelude::generic_result::{DataOneof, GenericStatus};
use modal_rust_testkit::prelude::*;
use serde_json::json;

fn output(handler: HandlerFn, req: &Request, idx: i32, attempt: u32) -> FunctionGetOutputsItem {
    let result = match handler(&serde_json::to_vec(req).unwrap()) {
        Ok(value) => {
            let value: Payload = serde_json::from_slice(&value).unwrap();
            let envelope = json!({"ok": true, "value": value}).to_string();
            GenericResult {
                status: GenericStatus::Success as i32,
                data_oneof: Some(DataOneof::Data(codec::encode(&envelope).unwrap())),
                ..Default::default()
            }
        }
        Err(err) => GenericResult {
            status: GenericStatus::Failure as i32,
            exception: format!("modal-rust:function-error:v1:{}", err.to_envelope()),
            ..Default::default()
        },
    };
    FunctionGetOutputsItem {
        idx,
        retry_count: attempt,
        data_format: DataFormat::Cbor as i32,
        result: Some(result),
        ..Default::default()
    }
}

async fn exercise(resource: &str, failures: u32, mapped: bool, delegated: bool) {
    let req = Request {
        resource: resource.into(),
        failures,
    };
    let ready = Request {
        resource: format!("{resource}-ready"),
        failures: 0,
    };
    let (registry, configs) = modal_rust::from_inventory_with_configs();
    let handler = registry.get("fetch").unwrap();
    let input = req.clone();
    let control = ready.clone();
    let count = AtomicU32::new(0);
    let mock = MockModal::builder()
        .on_function_map(move |req| {
            Ok(FunctionMapResponse {
                function_call_id: "fc-1".into(),
                function_call_jwt: "fc-jwt".into(),
                pipelined_inputs: req
                    .pipelined_inputs
                    .iter()
                    .map(|item| FunctionPutInputsResponseItem {
                        idx: item.idx,
                        input_id: "in-0".into(),
                        input_jwt: "in-0-jwt".into(),
                    })
                    .collect(),
                sync_client_retries_enabled: delegated,
                retry_policy: Some(FunctionRetryPolicy {
                    retries: 2,
                    ..Default::default()
                }),
                ..Default::default()
            })
        })
        .on_function_get_outputs(move |poll| {
            if poll.timeout == 0.0 && poll.clear_on_success {
                return Ok(FunctionGetOutputsResponse::default());
            }
            // The healthy input arrives on a separate page while the failed
            // input waits for its retry. The server sees only running tokens.
            if mapped && poll.last_entry_id == "1-0" {
                return Ok(FunctionGetOutputsResponse {
                    outputs: vec![output(handler, &control, 0, 0)],
                    last_entry_id: "1-1".into(),
                    ..Default::default()
                });
            }
            let attempt = count.fetch_add(1, Ordering::SeqCst);
            let mut outputs = vec![output(handler, &input, i32::from(mapped), attempt)];
            if mapped && attempt == 0 {
                // A duplicate failed output must not spend another retry.
                outputs.push(outputs[0].clone());
            }
            Ok(FunctionGetOutputsResponse {
                outputs,
                last_entry_id: format!("{}-0", attempt + 1),
                ..Default::default()
            })
        })
        .start()
        .await
        .unwrap();

    let app = App::connect_at_with_configs(
        "mock",
        registry,
        configs
            .into_iter()
            .map(|(name, opts)| (name.to_owned(), opts)),
        mock.url(),
        RemoteConfig {
            package: "example-retries".into(),
            local_root: env!("CARGO_MANIFEST_DIR").into(),
            cache: false,
            use_cargo_scoping: false,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let func = app.function("fetch");
    let result = if mapped {
        func.map::<_, Payload, _>([ready, req])
            .await
            .map(|mut values| {
                assert_eq!(values.len(), 2);
                assert_eq!(values[0].attempt, 1);
                values.pop().unwrap()
            })
    } else {
        func.remote::<_, Payload>(req).await
    };

    let retries = if delegated { failures.min(2) } else { 0 };
    let attempts = retries + 1;
    let polls = mock.requests::<FunctionGetOutputsRequest>();
    let control_page = mapped && retries > 0;
    assert_eq!(
        polls.iter().filter(|poll| poll.timeout > 0.0).count(),
        attempts as usize + usize::from(control_page)
    );
    if control_page {
        assert_eq!(polls[1].input_jwts, ["in-0-jwt"]);
        assert_eq!(polls[2].input_jwts, ["in-1-jwt-retried"]);
    }
    let requests = mock.requests::<FunctionRetryInputsRequest>();
    assert_eq!(requests.len(), retries as usize);
    let original = if mapped {
        mock.last::<FunctionPutInputsRequest>().unwrap().inputs[1].clone()
    } else {
        mock.last::<FunctionMapRequest>().unwrap().pipelined_inputs[0].clone()
    };
    for (i, request) in requests.iter().enumerate() {
        assert_eq!(request.function_call_jwt, "fc-jwt");
        assert_eq!(request.inputs.len(), 1);
        let retry = &request.inputs[0];
        assert_eq!(retry.input, original.input, "resend unchanged bytes");
        if mapped {
            assert_eq!(retry.retry_count, i as u32 + 1);
            assert_eq!(retry.input_jwt, format!("in-1-jwt{}", "-retried".repeat(i)));
        }
    }

    if failures < attempts {
        let fetched = result.unwrap();
        assert_eq!(fetched.resource, resource);
        assert_eq!(fetched.attempt, attempts);
    } else {
        let Err(Error::Runner(RunnerError::Function { message, details })) = result else {
            panic!("expected structured handler failure, got {result:?}");
        };
        assert_eq!(
            message,
            format!("{resource} unavailable on attempt {attempts}")
        );
        assert_eq!(
            details,
            Some(json!({"resource":resource, "attempt":attempts}))
        );
    }
}

#[tokio::test]
async fn unary_recovers() {
    exercise("unary", 1, false, true).await;
}

#[tokio::test]
async fn unary_exhausts() {
    exercise("unary-exhaust", 3, false, true).await;
}

#[tokio::test]
async fn map_retries_only_the_failed_input() {
    exercise("map", 2, true, true).await;
}

#[tokio::test]
async fn map_exhausts() {
    exercise("map-exhaust", 3, true, true).await;
}

#[tokio::test]
async fn map_does_not_repeat_server_retries() {
    exercise("map-server", 3, true, false).await;
}
