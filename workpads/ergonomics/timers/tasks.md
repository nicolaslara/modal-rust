# Scheduled functions

Completed on 2026-12-15.

- [x] Route timer calls with no arguments to the named deployed Rust function.
- [x] Preserve explicit calls, the runner protocol and the build boundary.
- [x] Reject incompatible signatures and test the Python adapter, deployment plan and example.
- [x] Keep the README, guide, reference and Python comparison accurate.

## Verification

- `cargo test -p modal-rust -p modal-rust-macros -p example-scheduled-job schedul` passed 9 tests on the laptop.
- `cargo test -p example-scheduled-job` passed 4 unit tests, 2 integration tests and 1 compile-fail doctest. One integration test also runs in the filtered command.
- `cargo fmt --check`, `bash -n scripts/check-examples.sh`, `cargo clippy -p modal-rust -p modal-rust-macros -p example-scheduled-job --all-targets -- -D warnings` and `cargo clippy -p modal-rust -p modal-rust-macros -- -D warnings` passed.
- [Development deployment and call evidence](knowledge.md) and [sources](references.md).
