//! Exercise the Volume facade against the in-process mock. The upload
//! backend reports no missing blocks, so uploads never contact object
//! storage. Downloads use a loopback HTTP server to verify byte order,
//! zero padding, plan validation and failures without credentials.

use std::io::Write;

use modal_rust::Volume;
use modal_rust_testkit::prelude::*;

fn tmpdir() -> std::path::PathBuf {
    // A monotone per-process counter, NOT a timestamp: two tests calling this
    // concurrently can tie on `SystemTime::now()` nanos and end up SHARING a
    // directory (each then sees the other's files — a flaky count mismatch).
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let d = std::env::temp_dir().join(format!(
        "mr-vol-facade-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write_file(path: &std::path::Path, bytes: &[u8]) {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).unwrap();
    }
    let mut f = std::fs::File::create(path).unwrap();
    f.write_all(bytes).unwrap();
}

/// A single small file uploads cleanly: the volume resolves, and the put
/// converges (mock reports no missing blocks) with the right file/byte counts.
#[tokio::test]
async fn volume_put_single_file_round_trip() {
    let mock = MockModal::start().await.expect("mock up");
    let dir = tmpdir();
    let f = dir.join("weights.bin");
    write_file(&f, b"hello world");

    let vol = Volume::from_name_at("models", mock.url())
        .await
        .expect("resolve volume");
    assert!(vol.volume_id().starts_with("vo-"));
    assert_eq!(vol.name(), "models");

    let stats = vol
        .put(&f, "w/weights.bin", false)
        .await
        .expect("volume put");
    assert_eq!(stats.files, 1);
    assert_eq!(stats.bytes, b"hello world".len() as u64);
    // Mock reports no missing blocks ⇒ nothing actually PUT to object storage.
    assert_eq!(stats.blocks_uploaded, 0);

    std::fs::remove_dir_all(&dir).ok();
}

/// A directory uploads recursively: every regular file is declared in ONE
/// `VolumePutFiles2`, and the stats reflect the full set.
#[tokio::test]
async fn volume_put_directory_round_trip() {
    let mock = MockModal::start().await.expect("mock up");
    let dir = tmpdir();
    write_file(&dir.join("a.txt"), b"aaa");
    write_file(&dir.join("sub/b.txt"), b"bbbb");

    let vol = Volume::from_name_at("dataset", mock.url())
        .await
        .expect("resolve volume");
    let stats = vol.put(&dir, "dst", false).await.expect("volume put dir");
    assert_eq!(stats.files, 2);
    assert_eq!(stats.bytes, 3 + 4);
    assert_eq!(stats.blocks_uploaded, 0);

    std::fs::remove_dir_all(&dir).ok();
}

/// Serve a fixed response on loopback. Closing each connection also tests
/// block ordering across independent object storage requests.
async fn block_url(status: u16, bytes: &'static [u8]) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/block?signature=test-only",
        listener.local_addr().unwrap()
    );
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 1024];
        let n = socket.read(&mut buf).await.unwrap();
        assert!(buf[..n].starts_with(b"GET "));
        let headers = format!(
            "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        socket.write_all(headers.as_bytes()).await.unwrap();
        socket.write_all(bytes).await.unwrap();
    });
    url
}

#[tokio::test]
async fn volume_download_restores_each_block_in_order() {
    let first = block_url(200, b"head").await;
    let last = block_url(200, b"tail").await;
    let size = modal_rust::sdk::ops::volume::VOLUME_BLOCK_SIZE + 5;
    let mock = MockModal::builder()
        .on_volume_get_file2(move |_| {
            Ok(VolumeGetFile2Response {
                get_urls: vec![first.clone(), last.clone()],
                size,
                start: 0,
                len: size,
            })
        })
        .start()
        .await
        .unwrap();
    let volume = Volume::from_name_at("logs", mock.url()).await.unwrap();
    let mut bytes = vec![];
    let count = volume
        .read_file_into("/data/log", &mut bytes)
        .await
        .unwrap();
    let req = mock.last::<VolumeGetFile2Request>().unwrap();
    assert_eq!(req.volume_id, volume.volume_id());
    assert_eq!(req.path, "data/log");
    assert_eq!((req.start, req.len, req.client_pads_blocks), (0, 0, true));
    assert_eq!(count, size);
    assert_eq!(bytes.len(), size as usize);
    assert_eq!(&bytes[..4], b"head");
    assert!(bytes[4..bytes.len() - 5].iter().all(|&b| b == 0));
    assert_eq!(&bytes[bytes.len() - 5..], b"tail\0");
}

#[tokio::test]
async fn volume_read_file_handles_empty_data_and_transfer_failures() {
    let ok = block_url(200, b"abc").await;
    let oversized = block_url(200, b"abcd").await;
    let denied = block_url(403, b"forbidden").await;
    let mock = MockModal::builder()
        .on_volume_get_file2(move |req| {
            let urls = match req.path.as_str() {
                "empty" => return Ok(VolumeGetFile2Response::default()),
                "ok" => vec![ok.clone()],
                "oversized" => vec![oversized.clone()],
                "denied" => vec![denied.clone()],
                "incomplete" => vec![],
                _ => unreachable!(),
            };
            Ok(VolumeGetFile2Response {
                get_urls: urls,
                size: 3,
                start: 0,
                len: 3,
            })
        })
        .start()
        .await
        .unwrap();
    let volume = Volume::from_name_at("logs", mock.url()).await.unwrap();
    assert!(volume.read_file("../invalid").await.is_err());
    assert_eq!(mock.took::<VolumeGetFile2Request>(), 0);
    assert_eq!(volume.read_file("ok").await.unwrap(), b"abc");
    assert!(volume.read_file("empty").await.unwrap().is_empty());
    assert!(volume.read_file("oversized").await.is_err());
    assert!(volume.read_file("incomplete").await.is_err());
    let msg = volume.read_file("denied").await.unwrap_err().to_string();
    assert!(msg.contains("403"));
    assert!(!msg.contains("signature"));
}
