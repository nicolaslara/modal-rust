//! Run on a development server with `cargo test -p modal-rust --features live
//! --test live_storage -- --ignored --nocapture`. Each probe creates a unique
//! resource and deletes it by id, including when a check returns an error.

#![cfg(feature = "live")]

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{ensure, Result};
use modal_rust::sdk::{config::read_modal_config, ModalClient};
use modal_rust::{Dict, Queue, Volume};

async fn development_client() -> Result<(ModalClient, String)> {
    let config = read_modal_config()?;
    let url = config.server_url.trim_end_matches('/');
    ensure!(
        ["http://localhost:", "http://127.0.0.1:"]
            .iter()
            .any(|prefix| url
                .strip_prefix(prefix)
                .is_some_and(|port| port.parse::<u16>().is_ok())),
        "set MODAL_SERVER_URL to the loopback development server"
    );
    let id = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let name = format!("rust-storage-{}-{id}", std::process::id());
    eprintln!("testing {name}");
    Ok((ModalClient::from_config(config).await?, name))
}

#[tokio::test]
#[ignore = "requires a local development server"]
async fn dict_batch_and_iteration() -> Result<()> {
    let (client, name) = development_client().await?;
    let dict = Dict::from_name(&name).await?;
    let result: Result<()> = async {
        dict.update([("alpha", 1_i64), ("beta", 2)]).await?;
        let mut items = dict.items::<i64>().await?;
        let mut entries = Vec::new();
        while let Some(entry) = items.next().await? {
            entries.push(entry);
        }
        entries.sort();
        ensure!(entries == [("alpha".to_owned(), 1), ("beta".to_owned(), 2)]);
        Ok(())
    }
    .await;
    client.dict_delete(dict.dict_id()).await?;
    result
}

#[tokio::test]
#[ignore = "requires a local development server"]
async fn queue_named_partition() -> Result<()> {
    let (client, name) = development_client().await?;
    let queue = Queue::from_name(&name).await?;
    let result: Result<()> = async {
        let part = queue
            .partition("jobs")?
            .with_partition_ttl(Duration::from_secs(60))?;
        part.put_many(&[1_i64, 2]).await?;
        ensure!(queue.len().await? == 0 && queue.total_len().await? == 2);
        ensure!(
            part.get_many::<i64>(2, Some(Duration::from_secs(5)))
                .await?
                == [1, 2]
        );
        Ok(())
    }
    .await;
    client.queue_delete(queue.queue_id()).await?;
    result
}

#[tokio::test]
#[ignore = "requires a local development server and object storage"]
async fn volume_file_round_trip() -> Result<()> {
    let (client, name) = development_client().await?;
    let volume = Volume::from_name(&name).await?;
    let result: Result<()> = async {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/live_storage.rs");
        volume.put(&path, "sample", false).await?;
        ensure!(volume.read_file("sample").await? == include_bytes!("live_storage.rs"));
        Ok(())
    }
    .await;
    client.volume_delete(volume.volume_id()).await?;
    result
}
