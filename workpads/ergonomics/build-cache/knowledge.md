# Run build cache findings

2026-12-17. On a shared volume the source-only key could return a runner
compiled with `RUSTFLAGS=--cfg one` for a fresh build requesting
`--cfg two`. A package and its mounted files can be identical in both builds.

The wrapper probes Cargo and rustc in the source directory, folds the host
triples, Modal image ID, build command and compiler settings into a build
configuration digest, then extends it with separately hashed paths and
contents. This covers the injected runner, manifests and lockfile. Only
digests appear in cache names. Source edits can reuse a compatible Cargo
archive. Distinct configurations require additional volume space. A failed
probe, missing image ID or lockfile, unreadable file or symlink bypasses
both persisted caches. A warm process reuses the runner it built.

Custom environment variables and mutable volumes read by build scripts are
outside the key. Use `cache = false` for those builds. Deploy is unchanged.

## Offline verification on Nicolass-MacBook-Pro.local

- `python3 -B crates/modal-rust/src/remote/wrapper_test.py` passed 16 tests.
  The real Cargo test built an isolated package offline. Three independent
  wrappers on the same cache printed `one`, `one`, `two` with a cache hit on
  the second invocation and a build on the third.
- `cargo fmt --check` and `git diff --check` passed.
- The focused check used temporary directories and mocked archive transfer.
  It did not exercise Modal volume commits, live container timing or deploy.
