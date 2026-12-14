//! Load an embedding model when the first method runs in a process.
//!
//! The local test calls both methods in one process. On Modal each method
//! gets a separate Function, even when both inherit the same configuration.
//! The manifest test checks that the GPU override applies only to `embed`.

mod embedding;

use modal_rust::cls;

use embedding::Model;
pub use embedding::EMBED_DIMENSIONS;
// Re-exported for `tests/local.rs`: lets the offline test PROVE `#[enter]` (which calls
// `Model::load`) ran exactly once across many method calls — the load-once win.
pub use embedding::load_count;

/// The expensive state, loaded ONCE per warm container. A PLAIN struct — no macro on the
/// type. It just holds the loaded embedding [`Model`]; all class-level config rides on
/// the `#[cls(..)]` attribute on the impl block below.
//
// README drift-guard: the region between the begin/end markers below is kept
// byte-identical to the ```rust cls block in README.md (see tests/readme_drift.rs).
// cls:begin
pub struct Embedder {
    model: Model,
}

#[cls(gpu = "T4", timeout = 600)]
impl Embedder {
    /// Initialize once per runner process.
    #[enter]
    fn load() -> anyhow::Result<Self> {
        Ok(Embedder {
            model: Model::load(),
        })
    }

    /// Override the GPU while inheriting the class timeout.
    #[method(gpu = "A10G")]
    fn embed(&self, text: String) -> anyhow::Result<Vec<f32>> {
        Ok(self.model.embed(&text))
    }

    #[method]
    fn dim(&self) -> anyhow::Result<usize> {
        Ok(self.model.dim())
    }
}
// cls:end
