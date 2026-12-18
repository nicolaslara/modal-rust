# Match Python protocol 4 for large Dict keys

Status: complete, 2026-12-17

- [x] Test ASCII and multi-byte strings on both sides of 65,536 encoded bytes.
- [x] Verify typed operations against actual Python pickle bytes.
- [x] Document how to migrate existing Rust-written keys without overwriting data.

[Failure, Python measurements and migration](knowledge.md) · [Sources](references.md)

| Offline verification on the devbox | Result |
| --- | --- |
| `cargo test --locked -p modal-rust --test mock_dict_queue` | 15 passed |
| `cargo test --locked -p modal-rust-sdk --lib pickle::tests` | 14 passed |
| `cargo test --locked -p example-dict-kv --test mock_dict` | 3 passed |
| `cargo test -p example-dict-kv --test mock_dict copy_a_large_legacy_key_without_overwriting_python_data` | 1 passed |
| `cargo clippy --locked -p modal-rust-sdk -p modal-rust -p example-dict-kv --all-targets -- -D warnings` | Passed |

`cargo fmt --check` and `git diff --check` passed locally. No live Modal
calls were made.
