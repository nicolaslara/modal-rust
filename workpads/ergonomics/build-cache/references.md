# Run build cache references

Inspected 2026-12-17.

- [Build cache contract](../../architecture/boundaries.md) section 7 defines
  build identity, source coverage and cache misses.
- [Workspace scoping](../../../crates/modal-rust/src/scope.rs) selects
  `Cargo.lock` and [runner generation](../../../crates/modal-rust/src/runner_gen.rs)
  supplies generated sources in the uploaded tree.
- [Run wrapper](../../../crates/modal-rust/src/remote/wrapper.py) reads
  `MODAL_IMAGE_ID` in the worker environment and probes `rustc -vV` and
  `cargo -vV` with the build environment.
- [Offline regression](../../../crates/modal-rust/src/remote/wrapper_test.py)
  reproduces changed compiler flags with a shared directory and disposable
  targets.
