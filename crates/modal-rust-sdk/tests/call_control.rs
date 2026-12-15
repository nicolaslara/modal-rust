use modal_rust_sdk::{Error, ModalClient};
use modal_rust_testkit::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[tokio::test]
async fn lost_response_reuses_key_but_separate_spawn_has_a_new_key() {
    let calls = AtomicUsize::new(0);
    let mock = MockModal::builder()
        .on_function_map(move |req| {
            let attempt = calls.fetch_add(1, Ordering::SeqCst);
            if attempt == 0 {
                return Err(tonic::Status::unavailable("lost response after acceptance"));
            }
            Ok(FunctionMapResponse {
                function_call_id: format!("fc-{attempt}"),
                pipelined_inputs: req
                    .pipelined_inputs
                    .iter()
                    .map(|input| FunctionPutInputsResponseItem {
                        idx: input.idx,
                        input_id: format!("in-{attempt}"),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })
        })
        .start()
        .await
        .unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    for _ in 0..2 {
        client.spawn_raw("fu-1", vec![42]).await.unwrap();
    }
    let keys = mock.log().map_keys();
    assert_eq!(keys.len(), 3);
    assert!(keys.iter().all(|k| uuid::Uuid::parse_str(k).is_ok()));
    assert_eq!(keys[0], keys[1]);
    assert_ne!(keys[1], keys[2]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn get_deadline_interrupts_a_stalled_poll_without_cancelling() {
    let mock = MockModal::builder()
        .on_function_get_outputs(|_| {
            std::thread::sleep(Duration::from_secs(1));
            Err(tonic::Status::internal("late failure"))
        })
        .start()
        .await
        .unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let result = tokio::time::timeout(
        Duration::from_millis(750),
        client.get_by_call_raw("fc-3", 0, Duration::from_millis(100)),
    )
    .await
    .expect("get waited for the server");
    assert!(matches!(result, Err(Error::Deadline(_))));
    assert_eq!(mock.took::<FunctionCallCancelRequest>(), 0);
    client.cancel_function_call("fc-3", true).await.unwrap();
    let req = mock.last::<FunctionCallCancelRequest>().unwrap();
    assert_eq!(req.function_call_id, "fc-3");
    assert!(req.terminate_containers);
    assert_eq!(req.function_id, None);
}
