use example_add::modal_registry;
use modal_rust::{App, RemoteConfig};
use modal_rust_testkit::prelude::*;
use std::path::Path;
use std::time::Duration;

#[tokio::test]
async fn cancel_while_get_is_pending() {
    let first_poll = std::sync::Arc::new(tokio::sync::Notify::new());
    let signal = first_poll.clone();
    let mock = MockModal::builder()
        .on_function_get_outputs(move |_| {
            signal.notify_one();
            Ok(FunctionGetOutputsResponse {
                num_unfinished_inputs: 1,
                ..Default::default()
            })
        })
        .start()
        .await
        .unwrap();
    let config = RemoteConfig {
        local_root: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/add"),
        package: "example-add".into(),
        use_cargo_scoping: false,
        ..RemoteConfig::default()
    };
    let app = App::connect_at_with("cancel", modal_registry(), mock.url(), config)
        .await
        .unwrap();
    let handle = app.function("add").spawn(1).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        tokio::select!{
            _ = handle.get::<String>(None) => panic!("get finished without a result"),
            result = async {first_poll.notified().await; handle.cancel(false).await} => result.unwrap(),
        }
    }).await.expect("cancel must not wait for get");
    let req = mock.last::<FunctionCallCancelRequest>().unwrap();
    assert_eq!(req.function_call_id, handle.function_call_id());
    assert!(!req.terminate_containers);
}
