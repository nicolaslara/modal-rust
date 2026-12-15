//! Hold all results until a second call reaches the server. An app-wide lock
//! around a poll would then prevent the condition that releases that poll.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use example_add::modal_registry;
use modal_rust::{App, RemoteConfig};
use modal_rust_testkit::prelude::*;
use tokio::sync::Notify;
use tokio::time::timeout;

async fn gated_app(test: &str) -> (App, MockModal, Arc<Notify>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let submitted = Arc::clone(&calls);
    let first_poll = Arc::new(Notify::new());
    let signal = Arc::clone(&first_poll);
    let creations = AtomicUsize::new(0);
    let mock = MockModal::builder()
        .on_function_create(move |_| {
            let id = creations.fetch_add(1, Ordering::Relaxed);
            Ok(FunctionCreateResponse {
                function_id: format!("fu-{id}"),
                handle_metadata: Some(FunctionHandleMetadata {
                    definition_id: format!("de-{id}"),
                    ..Default::default()
                }),
                ..Default::default()
            })
        })
        .on_function_map(move |req| {
            let id = submitted.fetch_add(1, Ordering::SeqCst);
            Ok(FunctionMapResponse {
                function_call_id: format!("fc-{id}"),
                pipelined_inputs: req
                    .pipelined_inputs
                    .iter()
                    .map(|item| FunctionPutInputsResponseItem {
                        idx: item.idx,
                        input_id: format!("in-{id}"),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })
        })
        .on_function_get_outputs(move |req| {
            if calls.load(Ordering::SeqCst) < 2 {
                signal.notify_one();
                return Ok(FunctionGetOutputsResponse {
                    num_unfinished_inputs: 1,
                    ..Default::default()
                });
            }
            let envelope =
                serde_json::json!({"ok": true, "value": req.function_call_id}).to_string();
            let bytes = modal_rust::sdk::codec::encode(&envelope).unwrap();
            Ok(FunctionGetOutputsResponse {
                outputs: vec![FunctionGetOutputsItem {
                    data_format: DataFormat::Cbor as i32,
                    result: Some(GenericResult {
                        status: generic_result::GenericStatus::Success as i32,
                        data_oneof: Some(generic_result::DataOneof::Data(bytes)),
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
    let config = RemoteConfig {
        local_root: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/add"),
        package: "example-add".into(),
        use_cargo_scoping: false,
        ..RemoteConfig::default()
    };
    let app = App::connect_at_with(test, modal_registry(), mock.url(), config)
        .await
        .unwrap();
    (app, mock, first_poll)
}

#[tokio::test]
async fn concurrent_first_calls_share_setup_but_have_independent_outputs() {
    let (app, mock, _) = gated_app("concurrent-remote").await;
    let add = app.function("add");
    let (a, b) = timeout(Duration::from_secs(5), async {
        tokio::try_join!(add.remote::<_, String>(1), add.remote::<_, String>(2))
    })
    .await
    .expect("both calls must reach FunctionMap before either can finish")
    .unwrap();
    let mut ids = [a, b];
    ids.sort();
    assert_eq!(ids, ["fc-0", "fc-1"]);
    assert_eq!(mock.took::<FunctionMapRequest>(), 2);
    assert_eq!(mock.took::<FunctionCreateRequest>(), 1);
    assert_eq!(mock.took::<AppPublishRequest>(), 1);
}

#[tokio::test]
async fn pending_get_allows_spawn_and_publication_of_another_entrypoint() {
    let (app, mock, first_poll) = gated_app("concurrent-get").await;
    let (first, second) = timeout(Duration::from_secs(5), async {
        let call = app.function("add").spawn(1).await?;
        tokio::try_join!(call.get::<String>(None), async {
            first_poll.notified().await;
            app.function("fail").spawn(2).await
        })
    })
    .await
    .expect("a pending get must not block a new spawn")
    .unwrap();
    assert_eq!(first, "fc-0");
    assert_eq!(second.function_call_id(), "fc-1");
    assert_eq!(mock.took::<FunctionMapRequest>(), 2);
}

#[tokio::test]
async fn concurrent_creates_publish_the_union() {
    let (app, mock, _) = gated_app("concurrent-publish").await;
    timeout(Duration::from_secs(5), async {
        let add = app.function("add");
        let fail = app.function("fail");
        tokio::try_join!(add.spawn(1), fail.spawn_map([2]))
    })
    .await
    .expect("both entrypoints should be published")
    .unwrap();
    let publishes = mock.requests::<AppPublishRequest>();
    assert_eq!(publishes.len(), 2);
    assert_eq!(publishes[0].function_ids.len(), 1);
    assert_eq!(publishes[1].function_ids.len(), 2);
    let (name, id) = publishes[0].function_ids.iter().next().unwrap();
    assert_eq!(&publishes[1].function_ids[name], id);
    assert_ne!(
        publishes[1].function_ids["add"],
        publishes[1].function_ids["fail"]
    );
    assert_eq!(publishes[1].definition_ids.len(), 2);
}

#[tokio::test]
async fn pending_map_allows_deployed_call() {
    let (app, _mock, first_poll) = gated_app("concurrent-map").await;
    let add = app.function("add");
    let (mapped, called) = timeout(Duration::from_secs(5), async {
        tokio::try_join!(add.map::<_, String, _>([1]), async {
            first_poll.notified().await;
            app.call::<_, String>("deployed", "add", 2).await
        })
    })
    .await
    .expect("a pending map must not block a deployed call")
    .unwrap();
    assert_eq!(mapped, ["fc-0"]);
    assert_eq!(called, "fc-1");
}
