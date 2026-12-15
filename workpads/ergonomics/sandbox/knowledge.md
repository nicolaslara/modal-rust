# Verification on 2026-12-15

On the laptop and devbox, `cargo test --locked -p modal-rust-sdk --test sandbox`
passed four tests against the test server, including paginated logs and termination.
On devbox-nicolas-5cb2 with the local Modal server,
`RUN_REMOTE=1 cargo run --locked -p example-sandbox-command --bin sandbox_command`
started a Sandbox with a 60-second timeout. Python printed `42` and exited.
Interactive input, additional exec sessions and snapshots are out of scope.
