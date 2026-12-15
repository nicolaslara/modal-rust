//! Drive the public facade against a mock that can withhold one result.
//! A pull counter makes consuming the iterator observable without timing sleeps.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use example_add_macro::{add, AddCall};
use modal_rust::{sdk::codec, App, Error, MapOrder, RemoteConfig};
use modal_rust_testkit::prelude::*;
use tokio::sync::Notify;
use tokio::time::timeout;

const LIMIT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Gate {
    first_polled: AtomicBool,
    second_ready: Notify,
    release_first: AtomicBool,
}

/// Each unary input carries its ordinal as the value of `a`. Derive the
/// response from that value, independent of the order requests arrive.
async fn gated_app() -> (App, MockModal, Arc<Gate>) {
    let gate = Arc::new(Gate::default());
    let control = gate.clone();
    let mock = MockModal::builder()
        .on_function_map(|req| {
            assert_eq!(req.function_call_type, FunctionCallType::Unary as i32);
            assert_eq!(req.pipelined_inputs.len(), 1);
            let input = req.pipelined_inputs[0].input.as_ref().unwrap();
            let Some(function_input::ArgsOneof::Args(bytes)) = &input.args_oneof else {
                panic!("inline input expected");
            };
            let ((_, json), _): ((String, String), HashMap<String, ()>) =
                codec::decode(bytes).unwrap();
            let input: add::Input = serde_json::from_str(&json).unwrap();
            Ok(FunctionMapResponse {
                function_call_id: format!("fc-{}", input.a),
                pipelined_inputs: vec![FunctionPutInputsResponseItem {
                    input_id: format!("in-{}", input.a),
                    ..Default::default()
                }],
                ..Default::default()
            })
        })
        .on_function_get_outputs(move |req| {
            let index: usize = req.function_call_id.strip_prefix("fc-").unwrap().parse().unwrap();
            if index == 0 {
                control.first_polled.store(true, Ordering::SeqCst);
            }
            if (index == 0 && !control.release_first.load(Ordering::SeqCst))
                || (index == 1 && !control.first_polled.load(Ordering::SeqCst))
            {
                return Ok(FunctionGetOutputsResponse {
                    num_unfinished_inputs: 1,
                    ..Default::default()
                });
            }
            let envelope = if index == 1 {
                control.second_ready.notify_one();
                serde_json::json!({"ok":false, "error":{"kind":"function_error","message":"bad input","details":null,"backtrace":""}})
            } else {
                serde_json::json!({"ok":true, "value": index + 10})
            };
            Ok(FunctionGetOutputsResponse {
                outputs: vec![FunctionGetOutputsItem {
                    data_format: DataFormat::Cbor as i32,
                    result: Some(GenericResult {
                        status: generic_result::GenericStatus::Success as i32,
                        data_oneof: Some(generic_result::DataOneof::Data(
                            codec::encode(&envelope.to_string()).unwrap(),
                        )),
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
    let app = App::connect_at_with(
        "map-stream",
        example_add::modal_registry(),
        mock.url(),
        config,
    )
    .await
    .unwrap();
    (app, mock, gate)
}

#[tokio::test]
async fn completion_order_yields_an_error_while_input_zero_is_pending() {
    let (app, mock, gate) = gated_app().await;
    let pulls = AtomicUsize::new(0);
    let inputs = (0..3).map(|a| {
        pulls.fetch_add(1, Ordering::SeqCst);
        add::Input { a, b: 10 }
    });
    let mut stream = app
        .add(99, 99)
        .map_stream(inputs, 2, MapOrder::Completion)
        .unwrap();
    assert_eq!(pulls.load(Ordering::SeqCst), 0);
    assert_eq!(mock.took::<FunctionMapRequest>(), 0);

    timeout(LIMIT, async {
        let (index, result) = stream.next().await.unwrap();
        assert_eq!(index, 1);
        assert!(matches!(result, Err(Error::Runner(_))));
        assert_eq!(mock.took::<FunctionMapRequest>(), 2);
        assert_eq!(pulls.load(Ordering::SeqCst), 2);

        // A free slot admits the third input while the first is still pending.
        let (index, result) = stream.next().await.unwrap();
        assert_eq!((index, result.unwrap()), (2, 12));
        gate.release_first.store(true, Ordering::SeqCst);
        let (index, result) = stream.next().await.unwrap();
        assert_eq!((index, result.unwrap()), (0, 10));
        assert!(stream.next().await.is_none());
    })
    .await
    .expect("a slow input must not block ready results");
    assert_eq!(mock.took::<FunctionCreateRequest>(), 1);
    assert_eq!(mock.took::<FunctionMapRequest>(), 3);
}

#[tokio::test]
async fn input_order_holds_ready_results_inside_the_bound() {
    let (app, mock, gate) = gated_app().await;
    let inputs = (0..3).map(|a| add::Input { a, b: 10 });
    let mut stream = app
        .function("add")
        .map_stream::<_, i64, _>(inputs, 2, MapOrder::Input)
        .unwrap();
    timeout(LIMIT, async {
        tokio::select! {
            item = stream.next() => panic!("yielded before index zero was released: {item:?}"),
            _ = gate.second_ready.notified() => {}
        }
        assert_eq!(mock.took::<FunctionMapRequest>(), 2);
        gate.release_first.store(true, Ordering::SeqCst);
        let (index, result) = stream.next().await.unwrap();
        assert_eq!((index, result.unwrap()), (0, 10));
        assert!(matches!(
            stream.next().await,
            Some((1, Err(Error::Runner(_))))
        ));
        let (index, result) = stream.next().await.unwrap();
        assert_eq!((index, result.unwrap()), (2, 12));
        assert!(stream.next().await.is_none());
    })
    .await
    .expect("the first two calls must progress concurrently");
}

#[tokio::test]
async fn dropping_a_stream_stops_pulling_from_an_infinite_iterator() {
    let (app, mock, gate) = gated_app().await;
    gate.release_first.store(true, Ordering::SeqCst);
    let pulls = AtomicUsize::new(0);
    let inputs = (0..).map(|a| {
        assert!(
            pulls.fetch_add(1, Ordering::SeqCst) < 1,
            "read ahead of bound"
        );
        add::Input { a, b: 10 }
    });
    let mut stream = app
        .add(0, 0)
        .map_stream(inputs, 1, MapOrder::Input)
        .unwrap();
    let (_, first) = timeout(LIMIT, stream.next()).await.unwrap().unwrap();
    assert_eq!(first.unwrap(), 10);
    drop(stream);
    assert_eq!(pulls.load(Ordering::SeqCst), 1);
    assert_eq!(mock.took::<FunctionMapRequest>(), 1);
}

#[tokio::test]
async fn empty_and_invalid_streams_do_not_provision_a_function() {
    let (app, mock, _) = gated_app().await;
    let bad = app.add(0, 0).map_stream([], 0, MapOrder::Input);
    assert!(matches!(bad, Err(Error::Config(_))));
    let mut empty = app
        .add(0, 0)
        .map_stream([], 2, MapOrder::Completion)
        .unwrap();
    assert!(empty.next().await.is_none());
    assert_eq!(mock.took::<FunctionCreateRequest>(), 0);
    assert_eq!(mock.took::<FunctionMapRequest>(), 0);
}
