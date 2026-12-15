//! Configure the retry count on the planned Function.
//!
//! The adapter returns a Rust `Err` as response data. This example tests
//! the policy and the handler separately. The caller controls `attempt`.

use modal_rust::function;
use serde::{Deserialize, Serialize};

/// The flaky downstream call, kept off this modal surface (see the module docs).
pub mod downstream;

/// The caller selects the simulated attempt. Modal does not alter this field.
#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    /// The resource id being fetched (echoed back on success).
    pub resource: String,
    /// Which attempt this is (1-based). Attempts before [`SETTLES_AT`] fail.
    pub attempt: u32,
}

/// The payload a successful fetch returns.
#[derive(Debug, Serialize, Deserialize)]
pub struct Payload {
    /// The resource that was fetched.
    pub resource: String,
    /// The attempt that finally succeeded.
    pub attempt: u32,
}

/// First simulated attempt that succeeds.
pub const SETTLES_AT: u32 = 3;

/// Return the deterministic result for this input. The retry policy applies
/// to failures visible to Modal, while handler errors travel as response data.
#[function(retries = 5)]
pub fn fetch(req: Request) -> anyhow::Result<Payload> {
    downstream::try_fetch(&req.resource, req.attempt)
}
