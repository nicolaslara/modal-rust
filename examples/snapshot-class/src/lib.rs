//! Prepare a class for snapshot capture during deployment.
//!
//! A restored runner can reuse the index. Initialization may run again
//! in a fresh process or when preparing a new snapshot.
//!

//! Here the expensive state is a sorted word-concordance [`Index`] over an embedded text
//! corpus (built in [`concordance`]): `#[enter]` tokenizes the corpus, counts every
//! word, and sorts the result so queries binary-search it. A real app would build a far
//! larger index (or load model weights); the shape is the same.
//!
//! - `#[enter] fn load() -> Result<Self>` runs ONCE and builds the [`Index`]; the macro
//!   moves it into a process-lifetime singleton. On a snapshot deploy this build is what
//!   the snapshot freezes.
//! - `#[method] fn search(&self, prefix)` queries the loaded index by `&self` — a binary
//!   search over the precomputed sorted vector. `#[method] fn vocabulary(&self)` reports
//!   the distinct-word count. Both reuse the same in-memory singleton.
//!
//! DEPLOY-ONLY effect: Modal only snapshots DEPLOYED apps, so the flag takes effect on
//! `deploy`, not `run`. It rides into the DEPLOY `FunctionCreate.checkpointing_enabled`
//! (proven offline by `tests/manifest.rs`); on `run` the wire is byte-identical to a
//! non-snapshot Cls.
//!
//! FROZEN-`#[enter]`-STATE CAVEAT: anything `#[enter]` captures — env vars, the wall
//! clock, RNG seeds, open connections — is frozen IN the snapshot and restored
//! when a container restores that snapshot. The snapshot is correct for the deterministic
//! index built here, but do NOT capture per-container or time-sensitive values in
//! `#[enter]` and expect them to differ across restores.
//!
//! The heavy build lives in its own module ([`concordance`]) so this file stays the clean
//! Modal surface — a plain `Concordance` struct plus the `#[cls]` impl that loads and
//! queries it. `tests/local.rs` proves OFFLINE that `#[enter]` runs exactly once across
//! many `.local()` calls and that the search is real; `tests/manifest.rs` proves
//! `enable_memory_snapshot` rides into the DEPLOY `FunctionCreate.checkpointing_enabled`
//! and NOT into the RUN manifest.

mod concordance;

use modal_rust::cls;

pub use concordance::Entry;
use concordance::Index;
// Re-exported for `tests/local.rs`: lets the offline test PROVE `#[enter]` (which calls
// `Index::build`) ran exactly once across many method calls — the load-once win.
pub use concordance::build_count;

/// The expensive state, built ONCE per warm container (and, on a snapshot deploy, frozen
/// into the memory snapshot so even cold containers restore it). A PLAIN struct — no
/// macro on the type. It just holds the loaded concordance [`Index`]; all class-level
/// config rides on the `#[cls(..)]` attribute on the impl block below.
//
// README drift-guard: the region between the begin/end markers below is kept
// byte-identical to the ```rust cls block in README.md (see tests/readme_drift.rs).
// cls:begin
pub struct Concordance {
    index: Index,
}

#[cls(enable_memory_snapshot = true, timeout = 600)] // memory-snapshot Cls (deploy-only effect).
impl Concordance {
    /// A snapshot can preserve this deterministic index across cold starts.
    #[enter]
    fn load() -> anyhow::Result<Self> {
        Ok(Concordance {
            index: Index::build(),
        })
    }

    /// Return every concordance entry whose word starts with `prefix`, reusing the
    /// already-built index by `&self` (a binary search over the precomputed sorted
    /// vector). Inherits `timeout = 600` from `#[cls]`.
    #[method]
    fn search(&self, prefix: String) -> anyhow::Result<Vec<Entry>> {
        Ok(self.index.search(&prefix))
    }

    /// Report how many distinct words the loaded index holds, reusing it by `&self`.
    #[method]
    fn vocabulary(&self) -> anyhow::Result<usize> {
        Ok(self.index.distinct_words())
    }
}
// cls:end
