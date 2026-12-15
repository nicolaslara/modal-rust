//! Retry a downstream fetch with exactly the same request on every attempt.

use modal_rust::function;
use serde::{Deserialize, Serialize};

mod downstream;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub resource: String,
    /// Number of failures to simulate before the downstream service recovers.
    pub failures: u32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Payload {
    pub resource: String,
    pub attempt: u32,
}

/// The caller receives both the display message and these structured fields.
#[derive(Debug, Serialize)]
pub struct Unavailable {
    pub resource: String,
    pub attempt: u32,
}

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} unavailable on attempt {}",
            self.resource, self.attempt
        )
    }
}

/// A first attempt and up to two retries. The container limit helps the
/// simulator share state across calls, but a replacement worker starts fresh.
#[function(retries = 2, max_containers = 1)]
pub fn fetch(req: Request) -> Result<Payload, Unavailable> {
    downstream::try_fetch(req)
}
