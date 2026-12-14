//! A deterministic downstream simulator for testing explicit inputs.

use crate::{Payload, SETTLES_AT};

/// Simulate a transient failure before [`SETTLES_AT`].
///
/// # Examples
///
/// ```
/// use example_retries::downstream::try_fetch;
/// use example_retries::SETTLES_AT;
/// assert!(try_fetch("weights.bin", 1).is_err()); // before SETTLES_AT -> transient fail
/// let ok = try_fetch("weights.bin", SETTLES_AT).unwrap();
/// assert_eq!(ok.resource, "weights.bin");
/// assert_eq!(ok.attempt, SETTLES_AT); // the attempt that finally succeeded
/// ```
pub fn try_fetch(resource: &str, attempt: u32) -> anyhow::Result<Payload> {
    if attempt < SETTLES_AT {
        anyhow::bail!(
            "transient downstream failure fetching {:?} (attempt {})",
            resource,
            attempt
        );
    }
    Ok(Payload {
        resource: resource.to_string(),
        attempt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_attempts_fail_transiently() {
        for attempt in 1..SETTLES_AT {
            assert!(
                try_fetch("weights.bin", attempt).is_err(),
                "attempt {attempt} is before SETTLES_AT and must fail",
            );
        }
    }

    #[test]
    fn settles_at_and_later_succeed() {
        let ok = try_fetch("weights.bin", SETTLES_AT).expect("settles at SETTLES_AT");
        assert_eq!(ok.resource, "weights.bin");
        assert_eq!(ok.attempt, SETTLES_AT);
        // A later attempt also succeeds.
        assert!(try_fetch("weights.bin", SETTLES_AT + 4).is_ok());
    }

    #[test]
    fn fetch_is_deterministic() {
        // Same (resource, attempt) -> same outcome, every time.
        assert!(try_fetch("a", 1).is_err());
        assert!(try_fetch("a", 1).is_err());
        assert_eq!(
            try_fetch("a", SETTLES_AT).unwrap().attempt,
            try_fetch("a", SETTLES_AT).unwrap().attempt,
        );
    }
}
