//! Client-driven retries of a SYNC call, through the public invoke interface against
//! the mock control plane.
//!
//! The server delegates retries by answering `FunctionMap` with
//! `sync_client_retries_enabled` and the function's retry policy. A failed attempt
//! then arrives as an ordinary output, and the client asks for another attempt with
//! `FunctionRetryInputs`. Expected behavior is the official client's
//! (`_Invocation.run_function`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use modal_rust_sdk::{Error, ModalClient};
use modal_rust_testkit::prelude::generic_result::{DataOneof, GenericStatus};
use modal_rust_testkit::prelude::*;

const CALL_JWT: &str = "fc-jwt";
const INPUT_JWT: &str = "in-jwt";

/// A `FunctionMap` answer that accepts the pipelined input and reports a retry
/// policy with `retries`, delegating them to the client or not.
fn map_response(delegated: bool, retries: u32) -> FunctionMapResponse {
    FunctionMapResponse {
        function_call_id: "fc-1".to_string(),
        pipelined_inputs: vec![FunctionPutInputsResponseItem {
            idx: 0,
            input_id: "in-0".to_string(),
            input_jwt: INPUT_JWT.to_string(),
        }],
        retry_policy: Some(FunctionRetryPolicy {
            retries,
            // Below the client's one-second floor, so each policy retry waits 1 s.
            initial_delay_ms: 1,
            backoff_coefficient: 1.0,
            ..Default::default()
        }),
        function_call_jwt: CALL_JWT.to_string(),
        sync_client_retries_enabled: delegated,
        ..Default::default()
    }
}

/// One output with `status`; a success carries the runner envelope for `42`.
fn output(status: GenericStatus) -> FunctionGetOutputsResponse {
    let data_oneof = (status == GenericStatus::Success).then(|| {
        let envelope = serde_json::json!({ "ok": true, "value": 42 }).to_string();
        DataOneof::Data(modal_rust_sdk::codec::encode(&envelope).unwrap())
    });
    FunctionGetOutputsResponse {
        outputs: vec![FunctionGetOutputsItem {
            idx: 0,
            data_format: DataFormat::Cbor as i32,
            result: Some(GenericResult {
                status: status as i32,
                exception: "boom".to_string(),
                data_oneof,
                ..Default::default()
            }),
            ..Default::default()
        }],
        last_entry_id: "1-0".to_string(),
        ..Default::default()
    }
}

/// A mock whose call fails with each of `attempts` in turn (the last one repeats).
async fn mock_with(delegated: bool, retries: u32, attempts: &[GenericStatus]) -> MockModal {
    let attempts = attempts.to_vec();
    let polled = Arc::new(AtomicUsize::new(0));
    MockModal::builder()
        .on_function_map(move |_req| Ok(map_response(delegated, retries)))
        .on_function_get_outputs(move |_req| {
            let n = polled.fetch_add(1, Ordering::SeqCst);
            Ok(output(attempts[n.min(attempts.len() - 1)]))
        })
        .start()
        .await
        .expect("mock up")
}

async fn invoke(mock: &MockModal) -> Result<String, Error> {
    let mut client = ModalClient::from_config(mock.modal_config())
        .await
        .expect("connect");
    let no_kwargs: HashMap<String, ()> = HashMap::new();
    client
        .invoke_cbor(
            "fu-1",
            &("add", r#"{"a":40,"b":2}"#.to_string()),
            &no_kwargs,
        )
        .await
}

#[tokio::test]
async fn internal_failures_are_retried_at_once_without_using_the_policys_retries() {
    use GenericStatus::{InternalFailure, Success};
    // Three lost attempts against a policy that allows ONE retry.
    let mock = mock_with(
        true,
        1,
        &[InternalFailure, InternalFailure, InternalFailure, Success],
    )
    .await;

    let envelope = invoke(&mock).await.expect("the fourth attempt succeeds");
    assert!(envelope.contains("42"), "{envelope}");

    let retried = mock.requests::<FunctionRetryInputsRequest>();
    assert_eq!(retried.len(), 3, "one retry per lost attempt");
    let sent = mock.last::<FunctionMapRequest>().expect("map");
    for req in &retried {
        assert_eq!(req.function_call_jwt, CALL_JWT);
        assert_eq!(req.inputs.len(), 1);
        assert_eq!(req.inputs[0].input_jwt, INPUT_JWT);
        assert_eq!(
            req.inputs[0].input, sent.pipelined_inputs[0].input,
            "the retry resends the original input"
        );
    }
    // Every poll names the input the client expects the server to be running.
    for poll in mock.requests::<FunctionGetOutputsRequest>() {
        assert_eq!(poll.input_jwts, vec![INPUT_JWT.to_string()]);
        assert_eq!((poll.start_idx, poll.end_idx), (Some(0), Some(0)));
    }
}

#[tokio::test]
async fn a_failed_attempt_is_retried_under_the_policy_and_can_succeed() {
    use GenericStatus::{Failure, Success};
    let mock = mock_with(true, 1, &[Failure, Success]).await;

    let started = std::time::Instant::now();
    let envelope = invoke(&mock).await.expect("the retry succeeds");
    assert!(envelope.contains("42"), "{envelope}");
    assert_eq!(mock.took::<FunctionRetryInputsRequest>(), 1);
    assert!(
        started.elapsed() >= std::time::Duration::from_secs(1),
        "a policy retry waits out its delay first"
    );
}

#[tokio::test]
async fn the_failure_is_returned_once_the_policys_retries_are_used_up() {
    let mock = mock_with(true, 1, &[GenericStatus::Failure]).await;

    let err = invoke(&mock).await.expect_err("every attempt fails");
    let msg = err.to_string();
    assert!(msg.contains("GENERIC_STATUS_FAILURE"), "{msg}");
    assert!(msg.contains("boom"), "{msg}");
    assert_eq!(
        mock.took::<FunctionRetryInputsRequest>(),
        1,
        "a policy of one retry asks for exactly one more attempt"
    );
}

#[tokio::test]
async fn a_terminated_call_is_not_retried() {
    let mock = mock_with(true, 3, &[GenericStatus::Terminated]).await;

    let err = invoke(&mock).await.expect_err("terminated");
    assert!(
        err.to_string().contains("GENERIC_STATUS_TERMINATED"),
        "{err}"
    );
    assert_eq!(mock.took::<FunctionRetryInputsRequest>(), 0);
}

#[tokio::test]
async fn the_client_does_not_retry_a_call_the_server_retries_itself() {
    // Same policy, but the server keeps the retries.
    let mock = mock_with(false, 3, &[GenericStatus::InternalFailure]).await;

    let err = invoke(&mock).await.expect_err("the failure is the result");
    assert!(
        err.to_string().contains("GENERIC_STATUS_INTERNAL_FAILURE"),
        "{err}"
    );
    assert_eq!(mock.took::<FunctionRetryInputsRequest>(), 0);
    for poll in mock.requests::<FunctionGetOutputsRequest>() {
        assert!(poll.input_jwts.is_empty());
        assert_eq!((poll.start_idx, poll.end_idx), (None, None));
    }
}

fn map_output(idx: i32, status: GenericStatus, retry_count: u32) -> FunctionGetOutputsItem {
    FunctionGetOutputsItem {
        idx,
        retry_count,
        data_format: DataFormat::Cbor as i32,
        result: Some(GenericResult {
            status: status as i32,
            exception: "transient failure".into(),
            data_oneof: (status == GenericStatus::Success)
                .then(|| DataOneof::Data(modal_rust_sdk::codec::encode(&idx).unwrap())),
            ..Default::default()
        }),
        ..Default::default()
    }
}

async fn recover_both_inputs(split: bool) {
    use GenericStatus::{Failure, Success};
    let mock = MockModal::builder()
        .on_function_map(|_| Ok(map_response(true, 1)))
        .on_function_get_outputs(move |poll| {
            if poll.clear_on_success {
                return Ok(FunctionGetOutputsResponse::default());
            }
            let (outputs, cursor) = match poll.last_entry_id.as_str() {
                "0-0" if split => (vec![map_output(0, Failure, 0)], "1-0"),
                "0-0" => (
                    vec![map_output(0, Failure, 0), map_output(1, Failure, 0)],
                    "2-0",
                ),
                "1-0" => (vec![map_output(1, Failure, 0)], "2-0"),
                _ => {
                    let mut successes = Vec::new();
                    for idx in [1, 0] {
                        if poll.input_jwts.contains(&format!("in-{idx}-jwt-retried")) {
                            successes.push(map_output(idx, Success, 1));
                        }
                    }
                    if successes.is_empty() {
                        return Err(tonic::Status::failed_precondition(
                            "polled only sleeping inputs",
                        ));
                    }
                    (successes, "3-0")
                }
            };
            Ok(FunctionGetOutputsResponse {
                outputs,
                last_entry_id: cursor.into(),
                ..Default::default()
            })
        })
        .start()
        .await
        .unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    // Two one-second delays fit only if they overlap.
    let values: Vec<i32> = client
        .map_cbor("fu-1", &[(0, ()), (1, ())], Duration::from_millis(1600))
        .await
        .unwrap();
    assert_eq!(values, [0, 1]);
    assert_eq!(mock.took::<FunctionRetryInputsRequest>(), 2);
    if split {
        let polls = mock.requests::<FunctionGetOutputsRequest>();
        assert_eq!(polls[1].input_jwts, ["in-1-jwt"]);
    }
}

#[tokio::test]
async fn simultaneous_failures_share_a_wait_even_on_separate_pages() {
    tokio::join!(recover_both_inputs(false), recover_both_inputs(true));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn retry_wakes_a_stalled_poll_without_skipping_its_cursor() {
    use GenericStatus::{Failure, Success};
    let mock = MockModal::builder()
        .on_function_map(|_| Ok(map_response(true, 1)))
        .on_function_get_outputs(|poll| {
            if poll.clear_on_success {
                return Ok(FunctionGetOutputsResponse::default());
            }
            if poll.last_entry_id == "0-0" {
                return Ok(FunctionGetOutputsResponse {
                    outputs: vec![map_output(0, Failure, 0)],
                    last_entry_id: "1-0".into(),
                    ..Default::default()
                });
            }
            if poll.input_jwts == ["in-1-jwt"] {
                std::thread::sleep(Duration::from_millis(1500));
                return Err(tonic::Status::failed_precondition("missed the retry timer"));
            }
            Ok(FunctionGetOutputsResponse {
                // A late duplicate of the original failure must be ignored.
                outputs: vec![
                    map_output(0, Failure, 0),
                    map_output(1, Success, 0),
                    map_output(0, Success, 1),
                ],
                last_entry_id: "2-0".into(),
                ..Default::default()
            })
        })
        .start()
        .await
        .unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let values: Vec<i32> = client
        .map_cbor("fu-1", &[(0, ()), (1, ())], Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(values, [0, 1]);
    let polls = mock.requests::<FunctionGetOutputsRequest>();
    assert_eq!(polls.len(), 4);
    assert_eq!(polls[1].input_jwts, ["in-1-jwt"]);
    assert_eq!(polls[2].input_jwts, ["in-0-jwt-retried", "in-1-jwt"]);
    assert_eq!(polls[1].last_entry_id, polls[2].last_entry_id);
    assert!(polls[3].clear_on_success);
    assert_eq!(mock.took::<FunctionRetryInputsRequest>(), 1);
}

#[tokio::test]
async fn map_returns_the_failure_when_backoff_cannot_fit() {
    let mock = mock_with(true, 1, &[GenericStatus::Failure]).await;
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let err = client
        .map_cbor::<_, _, i32>("fu-1", &[(0, ())], Duration::from_millis(500))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("boom"), "{err}");
    assert_eq!(mock.took::<FunctionRetryInputsRequest>(), 0);
}
