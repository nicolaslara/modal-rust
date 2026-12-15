//! A stand-in for a service that recovers between requests. A real downstream
//! service would own this state independently of the worker running `fetch`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use crate::{Payload, Request, Unavailable};

static ATTEMPTS: LazyLock<Mutex<HashMap<String, u32>>> = LazyLock::new(Default::default);

pub fn try_fetch(req: Request) -> Result<Payload, Unavailable> {
    let mut attempts = ATTEMPTS.lock().unwrap();
    let resource = req.resource;
    let count = attempts.entry(resource.clone()).or_default();
    *count += 1;
    let attempt = *count;
    if attempt <= req.failures {
        return Err(Unavailable { resource, attempt });
    }
    attempts.remove(&resource);
    Ok(Payload { resource, attempt })
}
