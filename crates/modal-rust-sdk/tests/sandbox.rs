use modal_rust_sdk::{Error, ImageSpec, ModalClient, SandboxExit};
use modal_rust_testkit::prelude::*;
use std::time::Duration;

#[tokio::test]
async fn run_command_poll_reattach_and_terminate() {
    let mock = MockModal::builder()
        .on_sandbox_wait(|req| {
            assert_eq!(req.sandbox_id, "sb-1");
            let result = (req.timeout > 0.0).then(|| GenericResult {
                status: generic_result::GenericStatus::Failure.into(),
                exitcode: 7,
                ..Default::default()
            });
            Ok(SandboxWaitResponse {
                result,
                ..Default::default()
            })
        })
        .start()
        .await
        .unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let sb = client
        .sandbox_create(
            "demo",
            &ImageSpec::default_base(),
            &["python", "-c", "print('a b')"],
            120,
        )
        .await
        .unwrap();
    assert_eq!(sb.id(), "sb-1");
    assert_eq!(sb.poll().await.unwrap(), None);
    let req = mock.last::<SandboxCreateRequest>().unwrap();
    assert_eq!(req.app_id, "ap-1");
    let def = req.definition.unwrap();
    assert_eq!(def.entrypoint_args, ["python", "-c", "print('a b')"]);
    assert_eq!(def.image_id, "im-1");
    assert_eq!(def.timeout_secs, 120);
    assert!(def.mount_ids.is_empty());
    let other = client.sandbox_from_id(sb.id()).await.unwrap();
    other.terminate().await.unwrap();
    assert_eq!(
        mock.last::<SandboxTerminateRequest>().unwrap().sandbox_id,
        sb.id()
    );
    assert_eq!(
        sb.wait(Duration::from_secs(5)).await.unwrap(),
        SandboxExit::Exited(7)
    );
    assert_eq!(mock.requests::<SandboxCreateRequest>().len(), 1);
}

#[tokio::test]
async fn output_resumes_at_cursor_and_checks_byte_limit() {
    let mock = MockModal::builder()
        .on_sandbox_logs(|req| {
            let (msg, eof) = match (req.file_descriptor(), req.last_entry_id.as_str()) {
                (FileDescriptor::Stdout, "") => ("hé", false),
                (FileDescriptor::Stdout, "page-1") => ("llo", true),
                (FileDescriptor::Stderr, "") => ("warn", true),
                _ => panic!("unexpected log cursor or descriptor"),
            };
            Ok(vec![TaskLogsBatch {
                items: vec![TaskLogs {
                    data: msg.into(),
                    ..Default::default()
                }],
                entry_id: "page-1".into(),
                eof,
                ..Default::default()
            }])
        })
        .start()
        .await
        .unwrap();
    let client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let sb = client.sandbox_from_id("sb-2").await.unwrap();
    let timeout = Duration::from_secs(3);
    assert_eq!(sb.stdout(6, timeout).await.unwrap(), "héllo");
    assert_eq!(sb.stderr(4, timeout).await.unwrap(), "warn");
    assert!(matches!(sb.stdout(5, timeout).await, Err(Error::Build(_))));
}

#[tokio::test]
async fn local_deadline_does_not_kill_remote_command() {
    let mock = MockModal::builder()
        .on_sandbox_wait(|_| Ok(Default::default()))
        .start()
        .await
        .unwrap();
    let client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    let sb = client.sandbox_from_id("sb-3").await.unwrap();
    assert!(matches!(
        sb.wait(Duration::from_millis(20)).await,
        Err(Error::Deadline(_))
    ));
    assert!(mock.requests::<SandboxTerminateRequest>().is_empty());
}

#[tokio::test]
async fn invalid_commands_are_rejected_before_app_creation() {
    let mock = MockModal::start().await.unwrap();
    let mut client = ModalClient::from_config(mock.modal_config()).await.unwrap();
    for (args, timeout) in [
        (vec![], 1),
        (vec![""], 1),
        (vec!["echo", "a\0b"], 1),
        (vec!["true"], 0),
    ] {
        assert!(matches!(
            client
                .sandbox_create("demo", &ImageSpec::default_base(), &args, timeout)
                .await,
            Err(Error::Invalid(_))
        ));
    }
    assert!(mock.requests::<AppGetOrCreateRequest>().is_empty());
}
