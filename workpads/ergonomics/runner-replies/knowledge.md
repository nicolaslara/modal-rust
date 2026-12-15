# Verification on 2026-12-15

Forcing a second caller between the first write and read swapped A and B on
[f88a7c7](https://github.com/nicolaslara/modal-rust/commit/f88a7c7).
With the per-adapter lock, `cargo test --locked -p own-runner-bin --test overlap`
passed on the laptop and devbox. Each adapter ran three pairs against the
real runner, covering warm reuse, a killed child with one-shot recovery,
and restart. A single child runs one exchange at a time. This test makes
no throughput claim.

The [hosted check](https://github.com/nicolaslara/modal-rust/actions/runs/49517947017)
reported a Cargo output collision. Building the stateful class binary and
asking that executable for `extract_metrics` returned `unknown_entrypoint`
with `Embedder.dim` and `Embedder.embed`. The workspace ownership assertion
reported both packages. The stateful class uses the generated runner, leaving
one owner for the shared output path.

On the laptop, `cargo test --locked -p stateful-class -p own-runner-bin`
passed 11 tests. Clippy passed for both packages. In a temporary build tree
created by `materialize_shadow`, `cargo build --offline -p stateful-class --bin modal_runner`
followed by `target/debug/modal_runner --entrypoint Embedder.dim --input-json '{}'`
returned `{"ok":true,"value":8}`.
