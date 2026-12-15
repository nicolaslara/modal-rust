# Concurrent calls through one App

Each invocation clones the client handle on the same connection. Setup keeps
a client with its image builder cache and the cumulative publication state
under one lock. Concurrent first calls for the same key share one setup.
An entrypoint whose setup is complete can run during another publication.
This change leaves per-container concurrency and the runner protocol alone.

On 2026-12-15, the three overlap tests timed out after five seconds on the
original implementation. The mock withholds all results until it receives
another submission. A waiting poll could hold the lock needed to submit it.

On the laptop, `cargo test --locked -p modal-rust --test app_concurrency --test mock_remote --test mock_table -p example-ways-to-call --bin ways_to_call`
passed 35 tests. The four concurrency tests cover two calls sharing one setup,
a new spawn during a pending get, a deployed call during map collection, and
two distinct creates preserving both published functions. These tests establish
client progress, without measuring remote execution time or throughput.

`cargo fmt --check` and `cargo clippy --locked -p modal-rust -p example-ways-to-call --all-targets -- -D warnings` passed.

The light build passed `cargo clippy --locked -p modal-rust -p modal-rust-macros -- -D warnings`.
`env -u RUN_REMOTE cargo run --locked -p example-ways-to-call --bin ways_to_call`
printed `square(6) -> 36`. Live calls were excluded from the laptop checks.

On 2026-12-15 on devbox-nicolas-5cb2, with the local server,
`RUN_REMOTE=1 cargo run --locked -p example-ways-to-call --bin ways_to_call`
returned 36 for remote, 49 for spawn and [4, 9, 16] for map.
The mock tests establish overlap. These values establish the live results.
