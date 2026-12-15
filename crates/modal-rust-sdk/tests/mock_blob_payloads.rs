//! Exercise the public client over real loopback gRPC and HTTP connections.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::put;
use axum::Router;
use base64::Engine;
use md5::{Digest, Md5};
use modal_rust_sdk::{codec, FunctionSpec, ModalClient};
use modal_rust_testkit::prelude::*;
use tokio::net::TcpListener;

const DEADLINE: Duration = Duration::from_secs(5);

struct Store {
    url: String,
    uploads: Arc<Mutex<Vec<Bytes>>>,
}

impl Store {
    async fn start(status: StatusCode, download: Vec<u8>) -> Self {
        let uploads = Arc::new(Mutex::new(Vec::new()));
        let received = uploads.clone();
        let route = put(move |headers: HeaderMap, body: Bytes| async move {
            let checksum = base64::engine::general_purpose::STANDARD.encode(Md5::digest(&body));
            assert_eq!(headers["content-md5"], checksum);
            received.lock().unwrap().push(body);
            status
        })
        .get(move || async move { (status, download) });
        let app = Router::new()
            .route("/blob", route)
            .layer(DefaultBodyLimit::max(3 * 1024 * 1024));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://{}/blob?signature=private",
            listener.local_addr().unwrap()
        );
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { url, uploads }
    }

    fn mock(&self) -> MockModalBuilder {
        let put_url = self.url.clone();
        let get_url = self.url.clone();
        MockModal::builder()
            .on_blob_create(move |req| {
                assert!(!req.content_md5.is_empty());
                Ok(BlobCreateResponse {
                    blob_id: "bl-in".into(),
                    upload_type_oneof: Some(blob_create_response::UploadTypeOneof::UploadUrl(
                        put_url.clone(),
                    )),
                    ..Default::default()
                })
            })
            .on_blob_get(move |_| {
                Ok(BlobGetResponse {
                    download_url: get_url.clone(),
                })
            })
    }
}

fn args(item: &FunctionPutInputsItem) -> &function_input::ArgsOneof {
    let input = item.input.as_ref().unwrap();
    assert_eq!(input.data_format, DataFormat::Cbor as i32);
    input.args_oneof.as_ref().unwrap()
}

fn output(idx: i32, data: generic_result::DataOneof) -> FunctionGetOutputsItem {
    FunctionGetOutputsItem {
        idx,
        data_format: DataFormat::Cbor as i32,
        result: Some(GenericResult {
            status: generic_result::GenericStatus::Success as i32,
            data_oneof: Some(data),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn blob_output(idx: i32) -> FunctionGetOutputsItem {
    output(idx, generic_result::DataOneof::DataBlobId("bl-out".into()))
}

fn outputs(items: Vec<FunctionGetOutputsItem>) -> FunctionGetOutputsResponse {
    FunctionGetOutputsResponse {
        outputs: items,
        last_entry_id: "1-0".into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn raw_inputs_use_sync_and_async_default_limits() {
    use function_input::ArgsOneof::*;
    let store = Store::start(StatusCode::OK, vec![]).await;
    let mock = store.mock().start().await.unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    for (is_async, limit) in [(false, 2 * 1024 * 1024), (true, 8 * 1024)] {
        for size in [limit - 1, limit, limit + 1] {
            let bytes = vec![42; size];
            if is_async {
                client.spawn_raw("fu-1", bytes.clone()).await.unwrap();
            } else {
                client
                    .invoke_raw_with_deadline("fu-1", bytes.clone(), DEADLINE)
                    .await
                    .unwrap();
            }
            let map = mock.last::<FunctionMapRequest>().unwrap();
            let input = args(&map.pipelined_inputs[0]);
            if size > limit {
                assert!(matches!(input, ArgsBlobId(id) if id == "bl-in"));
                assert_eq!(
                    store.uploads.lock().unwrap().last().unwrap().as_ref(),
                    bytes
                );
            } else {
                assert!(matches!(input, Args(data) if *data == bytes));
            }
        }
    }
    assert_eq!(mock.took::<BlobCreateRequest>(), 2);
}

#[tokio::test]
async fn created_function_limits_apply_to_clones_and_fallback_uses_the_same_blob() {
    let store = Store::start(StatusCode::OK, codec::encode(&42).unwrap()).await;
    let mock = store
        .mock()
        .on_function_create(|_| {
            Ok(FunctionCreateResponse {
                function_id: "fu-created".into(),
                handle_metadata: Some(FunctionHandleMetadata {
                    max_object_size_bytes: Some(0),
                    max_async_object_size_bytes: Some(128),
                    ..Default::default()
                }),
                ..Default::default()
            })
        })
        .on_function_map(|_| {
            Ok(FunctionMapResponse {
                function_call_id: "fc-1".into(),
                ..Default::default()
            })
        })
        .on_function_get_outputs(|_| Ok(outputs(vec![blob_output(0)])))
        .start()
        .await
        .unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let mut caller = client.clone();
    let spec = FunctionSpec::new("wrapper", "handler", "im-1");
    let id = client
        .function_create("ap-1", "fu-pre", &spec)
        .await
        .unwrap()
        .function_id;
    let result: i32 = caller.invoke_cbor(&id, &(10,), &()).await.unwrap();
    assert_eq!(result, 42);
    let call = caller.spawn_cbor(&id, &(11,), &()).await.unwrap();
    let result: i32 = caller.get_by_call_cbor(&call, 0, DEADLINE).await.unwrap();
    assert_eq!(result, 42);
    assert_eq!(mock.took::<BlobCreateRequest>(), 2);
    assert_eq!(mock.took::<BlobGetRequest>(), 2);
    assert_eq!(mock.last::<BlobGetRequest>().unwrap().blob_id, "bl-out");
    let submissions = mock.requests::<FunctionPutInputsRequest>();
    assert_eq!(submissions.len(), 2);
    for req in submissions {
        assert_eq!(
            args(&req.inputs[0]),
            &function_input::ArgsOneof::ArgsBlobId("bl-in".into())
        );
    }
    caller.spawn_raw("fu-other", vec![42]).await.unwrap();
    assert_eq!(mock.took::<BlobCreateRequest>(), 2);
}

#[tokio::test]
async fn deployed_map_checks_each_encoded_item_and_decodes_mixed_results_in_order() {
    use function_input::ArgsOneof::*;
    let inputs = [("a", ()), ("ab", ()), ("abc", ())];
    let limit = codec::encode(&inputs[1]).unwrap().len() as u64;
    let store = Store::start(StatusCode::OK, codec::encode(&2).unwrap()).await;
    let mock = store
        .mock()
        .on_function_get(move |_| {
            Ok(FunctionGetResponse {
                function_id: "fu-deployed".into(),
                handle_metadata: Some(FunctionHandleMetadata {
                    max_object_size_bytes: Some(limit),
                    max_async_object_size_bytes: Some(limit - 1),
                    ..Default::default()
                }),
                ..Default::default()
            })
        })
        .on_function_get_outputs(|_| {
            let inline = |v| generic_result::DataOneof::Data(codec::encode(&v).unwrap());
            Ok(outputs(vec![
                output(2, inline(3)),
                blob_output(1),
                output(0, inline(1)),
            ]))
        })
        .start()
        .await
        .unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let id = client
        .function_from_name("app", "handler", None)
        .await
        .unwrap();
    let values: Vec<i32> = client.map_cbor(&id, &inputs, DEADLINE).await.unwrap();
    assert_eq!(values, vec![1, 2, 3]);
    let (_, count) = client.spawn_map_cbor(&id, &inputs).await.unwrap();
    assert_eq!(count, 3);
    let puts = mock.requests::<FunctionPutInputsRequest>();
    assert_eq!(puts.len(), 2);
    for (put, inline_count) in puts.iter().zip([2, 1]) {
        assert_eq!(put.inputs.len(), 3);
        for (i, item) in put.inputs.iter().enumerate() {
            assert_eq!(item.idx, i as i32);
            let expected = if i < inline_count {
                Args(codec::encode(&inputs[i]).unwrap())
            } else {
                ArgsBlobId("bl-in".into())
            };
            assert_eq!(args(item), &expected);
        }
    }
    let uploads = store.uploads.lock().unwrap();
    assert_eq!(uploads.len(), 3);
    for (body, i) in uploads.iter().zip([2, 1, 2]) {
        assert_eq!(body.as_ref(), codec::encode(&inputs[i]).unwrap());
    }
}

#[tokio::test]
async fn failed_upload_does_not_submit_inputs_or_expose_the_signed_url() {
    let store = Store::start(StatusCode::FORBIDDEN, vec![]).await;
    let mock = store.mock().start().await.unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let err = client
        .spawn_raw("fu-1", vec![1; 8193])
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("403") && !err.contains("private"), "{err}");
    let err = client
        .spawn_map_cbor("fu-1", &[("ok", ()), (&"x".repeat(8193), ())])
        .await
        .unwrap_err();
    assert!(err.to_string().contains("403"));
    assert_eq!(mock.took::<FunctionMapRequest>(), 0);
    assert_eq!(mock.took::<FunctionPutInputsRequest>(), 0);
}

#[tokio::test]
async fn failed_download_and_invalid_cbor_propagate_to_typed_get() {
    for (status, reason) in [
        (StatusCode::NOT_FOUND, "404"),
        (StatusCode::OK, "cbor decode"),
    ] {
        let store = Store::start(status, vec![0xff]).await;
        let mock = store
            .mock()
            .on_function_get_outputs(|_| Ok(outputs(vec![blob_output(0)])))
            .start()
            .await
            .unwrap();
        let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
        let err = client
            .get_by_call_cbor::<String>("fc-1", 0, DEADLINE)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains(reason) && !err.contains("private"), "{err}");
        assert_eq!(mock.took::<BlobGetRequest>(), 1);
    }
}

#[tokio::test]
async fn fallback_upload_uses_the_successful_providers_blob_id() {
    let bad = Store::start(StatusCode::FORBIDDEN, vec![]).await;
    let good = Store::start(StatusCode::OK, vec![]).await;
    let items = vec![bad.url.clone(), good.url.clone()];
    let mock = MockModal::builder()
        .on_blob_create(move |_| {
            Ok(BlobCreateResponse {
                blob_ids: vec!["bl-first".into(), "bl-second".into()],
                upload_types_oneof: Some(blob_create_response::UploadTypesOneof::UploadUrls(
                    UploadUrlList {
                        items: items.clone(),
                    },
                )),
                ..Default::default()
            })
        })
        .start()
        .await
        .unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    client.spawn_raw("fu-1", vec![42; 8193]).await.unwrap();
    let map = mock.last::<FunctionMapRequest>().unwrap();
    assert_eq!(
        args(&map.pipelined_inputs[0]),
        &function_input::ArgsOneof::ArgsBlobId("bl-second".into())
    );
    assert_eq!(bad.uploads.lock().unwrap().len(), 1);
    assert_eq!(good.uploads.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn invalid_download_url_returns_an_error_without_leaking_the_signature() {
    let mock = MockModal::builder()
        .on_blob_get(|_| {
            Ok(BlobGetResponse {
                download_url: "invalid?signature=private".into(),
            })
        })
        .on_function_get_outputs(|_| Ok(outputs(vec![blob_output(0)])))
        .start()
        .await
        .unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let err = client
        .get_by_call_raw("fc-1", 0, DEADLINE)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("download") && !err.contains("private"),
        "{err}"
    );
}
