//! Single-part blob transfer for mount files and function payloads.
//! Signed URLs go directly to object storage without Modal credentials.

use std::time::Instant;

use base64::Engine;
use md5::Md5;
use sha2::{Digest, Sha256};

use crate::client::ModalClient;
use crate::error::{Error, Result};
use crate::proto::api::blob_create_response::{UploadTypeOneof, UploadTypesOneof};
use crate::proto::api::{BlobCreateRequest, BlobCreateResponse, BlobGetRequest};
use crate::retry::{jitter, RetryPolicy};

/// Files at or above this size go through the blob path instead of inline
/// `MountPutFile.data`. Matches Modal's `LARGE_FILE_LIMIT` (`blob_utils.py`) and
/// modal-rs `LARGE_FILE_BLOB_THRESHOLD_BYTES` (`blob_transfer.rs:8`).
pub const LARGE_FILE_BLOB_THRESHOLD: usize = 4 * 1024 * 1024;

/// The signed PUT must send the same Content-MD5 as the create request.
pub(crate) fn build_blob_create_request(data: &[u8]) -> BlobCreateRequest {
    let b64 = base64::engine::general_purpose::STANDARD;
    BlobCreateRequest {
        content_md5: b64.encode(Md5::digest(data)),
        content_sha256_base64: b64.encode(Sha256::digest(data)),
        content_length: data.len() as i64,
    }
}

/// Each candidate URL is signed for its own blob ID. Keep them paired
/// when retrying with the next provider after a failed transfer.
fn upload_targets(resp: BlobCreateResponse) -> Result<Vec<(String, String)>> {
    let targets = match (resp.upload_types_oneof, resp.upload_type_oneof) {
        (Some(UploadTypesOneof::UploadUrls(urls)), _) => {
            if urls.items.len() != resp.blob_ids.len() {
                return Err(Error::build(
                    "BlobCreate returned mismatched blob IDs and upload URLs",
                ));
            }
            resp.blob_ids.into_iter().zip(urls.items).collect()
        }
        (None, Some(UploadTypeOneof::UploadUrl(url))) => vec![(resp.blob_id, url)],
        (Some(UploadTypesOneof::Multiparts(_)), _)
        | (None, Some(UploadTypeOneof::Multipart(_))) => {
            return Err(Error::invalid("multipart blob uploads are unsupported"));
        }
        (None, None) => Vec::new(),
    };
    if targets.is_empty()
        || targets
            .iter()
            .any(|(id, url)| id.is_empty() || url.is_empty())
    {
        return Err(Error::build(
            "BlobCreate did not return a blob ID and upload URL",
        ));
    }
    Ok(targets)
}

impl ModalClient {
    pub(crate) async fn blob_create_and_put(&self, data: &[u8]) -> Result<String> {
        let req = build_blob_create_request(data);
        let checksum = req.content_md5.clone();
        let resp = self
            .retry_rpc("blob_create", req, |mut stub, req| async move {
                stub.blob_create(req).await
            })
            .await?;

        let mut targets = upload_targets(resp)?.into_iter().peekable();
        let http = http_client()?;
        while let Some((id, url)) = targets.next() {
            let request = http
                .put(url)
                .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                .header("Content-MD5", &checksum)
                .body(data.to_vec());
            match transfer(request, "upload PUT").await {
                Ok(_) => return Ok(id),
                Err(err) if targets.peek().is_none() => return Err(err),
                Err(_) => continue,
            }
        }
        unreachable!("upload_targets guarantees a nonempty list")
    }

    pub(crate) async fn blob_get(&self, blob_id: String) -> Result<Vec<u8>> {
        let req = BlobGetRequest {
            blob_id,
            ..Default::default()
        };
        let resp = self
            .retry_rpc("blob_get", req, |mut stub, req| async move {
                stub.blob_get(req).await
            })
            .await?;
        let request = http_client()?.get(resp.download_url);
        let bytes = transfer(request, "download GET")
            .await?
            .bytes()
            .await
            .map_err(|e| Error::build(format!("blob download failed: {}", e.without_url())))?;
        Ok(bytes.to_vec())
    }
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| Error::build(format!("blob HTTP client: {}", e.without_url())))
}

/// Retry idempotent transfers on timeouts, connection failures, 5xx and 429.
/// Signed query strings must stay out of both retry logs and returned errors.
async fn transfer(request: reqwest::RequestBuilder, operation: &str) -> Result<reqwest::Response> {
    let policy = RetryPolicy::default();
    let start = Instant::now();
    let mut delay = policy.base_delay;
    let mut attempt = 1u32;
    loop {
        let remaining = policy.total_deadline.saturating_sub(start.elapsed());
        let outcome = request
            .try_clone()
            .ok_or_else(|| Error::build(format!("invalid blob {operation} request")))?
            .timeout(remaining)
            .send()
            .await;

        let (err, transient) = match outcome {
            Ok(resp) if resp.status().is_success() => return Ok(resp),
            Ok(resp) => {
                let status = resp.status();
                (
                    Error::build(format!(
                        "blob {operation} returned non-success status {status}"
                    )),
                    status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS,
                )
            }
            Err(e) => {
                let retryable = e.is_timeout() || e.is_connect();
                (
                    Error::build(format!("blob {operation} failed: {}", e.without_url())),
                    retryable,
                )
            }
        };

        if !transient
            || attempt >= policy.max_attempts
            || start.elapsed() + delay >= policy.total_deadline
        {
            return Err(err);
        }
        eprintln!(
            "[retry] blob {operation} attempt {attempt}/{} after transient: {err}",
            policy.max_attempts
        );
        tokio::time::sleep(jitter(delay)).await;
        delay = delay.mul_f64(policy.delay_factor).min(policy.max_delay);
        attempt += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_blob_create_carries_length_and_b64_sha() {
        let data = b"hello blob";
        let req = build_blob_create_request(data);
        // content_length == data.len().
        assert_eq!(req.content_length, data.len() as i64);
        // content_sha256_base64 is the base64 SHA-256 of the bytes.
        let want = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(data));
        assert_eq!(req.content_sha256_base64, want);
        let md5 = base64::engine::general_purpose::STANDARD.encode(Md5::digest(data));
        assert_eq!(req.content_md5, md5);
    }

    #[test]
    fn build_blob_create_empty_bytes() {
        let req = build_blob_create_request(&[]);
        assert_eq!(req.content_length, 0);
        // SHA-256 of the empty string, base64-encoded.
        assert_eq!(
            req.content_sha256_base64,
            "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="
        );
    }
}
