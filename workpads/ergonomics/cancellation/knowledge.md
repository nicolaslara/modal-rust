# Verification on 2026-12-15

On the laptop and devbox, `cargo test --locked -p modal-rust-sdk --test call_control -p modal-rust --test cancellation`
passed three tests. A lost-response simulation observed the same key on
both attempts and a different key on an independent call. A 100 ms deadline
interrupted a one-second poll. The facade could request cancellation during a
pending get. A paused-clock unit test also checked the unary retry budget.

On devbox-nicolas-5cb2 with the local Modal server,
`RUN_REMOTE=1 CANCEL_JOB=1 cargo run --locked -p example-background-jobs --bin background_jobs`
submitted a job. Cancellation returned a missing input plane region error,
both immediately and with a 12-second delay. A Python 1.6.4 function sleeping
for 20 seconds returned the same error on `hold.spawn().cancel(terminate_containers=False)`.
These tests verify the request and error paths. A backend with cancellation
enabled is needed to verify that an executing job stops.
