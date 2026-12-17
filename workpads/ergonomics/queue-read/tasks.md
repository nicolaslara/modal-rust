# Read large Queue batches

Status: complete, 2026-12-17

- [x] Preserve all five 900 KiB items on a single read from default and named partitions.
- [x] Bound the decoder change to Queue reads and exercise it with the offline example.

[Failure, sizing and limitations](knowledge.md) · [Sources](references.md)

| Offline verification on the devbox | Result |
| --- | --- |
| `cargo test --locked -p modal-rust --test mock_dict_queue` | 15 passed |
| `cargo test --locked -p modal-rust-sdk --lib ops::queue` | 10 passed |
| `cargo test --locked -p example-queue-pipeline --test mock_queue` | 4 passed |
| `cargo test -p example-queue-pipeline --test mock_queue read_large_inputs_in_one_batch` | 1 passed |
| `cargo clippy --locked -p modal-rust-sdk -p modal-rust -p example-queue-pipeline --all-targets -- -D warnings` | Passed |

`cargo fmt --check` and `git diff --check` passed locally. No live Modal
calls were made.
