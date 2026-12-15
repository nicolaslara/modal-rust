# Storage operations

Completed on 2026-12-15.

- [x] Expose typed host-side Volume downloads, Dict batch updates and iteration.
- [x] Scope Queue operations to a partition and let producers choose its expiry.
- [x] Cover the wire requests and error paths offline. Keep examples, README, reference and Python comparison in sync.

## Verification on 2026-12-15

- `cargo test -p modal-rust --test mock_dict_queue --test mock_volume` passed 14 Dict and Queue tests and 4 Volume tests on the laptop.
- `cargo test -p modal-rust --lib volume_cleanup_targets_the_resolved_id` passed the Volume cleanup test.
- `cargo test -p example-queue-pipeline -p example-dict-kv -p example-volumes` passed 18 tests across the example crates, including the Volume doctest.
- `cargo run -q -p example-volumes --example download -- --help` printed `download <volume> <path>`.
- `cargo clippy -p modal-rust -p modal-rust-sdk -p modal-rust-testkit -p example-dict-kv -p example-queue-pipeline -p example-volumes --all-targets -- -D warnings` passed.
- `cargo clippy -p modal-rust -p modal-rust-macros -- -D warnings`, `cargo fmt --check`, `bash -n scripts/check-examples.sh` and `git diff --check` passed.
- The [development server probes](knowledge.md#development-server) passed 3 tests. See [sources](references.md) for the corresponding API definitions.
