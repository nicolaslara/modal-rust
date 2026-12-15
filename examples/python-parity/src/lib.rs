//! The Rust side of the shared Python and Rust examples.

use std::sync::atomic::{AtomicI64, Ordering};

use modal_rust::{cls, function};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub struct Item {
    pub id: String,
    pub units: i32,
    pub price: u32,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Total {
    pub id: String,
    pub cents: i64,
}

#[derive(Debug, Serialize)]
pub struct NegativeUnits {
    pub id: String,
}

impl std::fmt::Display for NegativeUnits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "negative units for {}", self.id)
    }
}

/// A permanent failure produces the same domain error on every attempt.
#[function(retries = 1)]
pub fn quote(item: Item) -> Result<Total, NegativeUnits> {
    if item.units < 0 {
        return Err(NegativeUnits { id: item.id });
    }
    Ok(Total {
        id: item.id,
        cents: i64::from(item.units) * i64::from(item.price),
    })
}

/// Local calls share one initialized instance in the runner process.
pub struct Counter {
    total: AtomicI64,
}

#[cls]
impl Counter {
    #[enter]
    fn start() -> Self {
        Self {
            total: AtomicI64::new(0),
        }
    }

    #[method]
    fn add(&self, units: i64) -> anyhow::Result<i64> {
        Ok(self.total.fetch_add(units, Ordering::SeqCst) + units)
    }
}
