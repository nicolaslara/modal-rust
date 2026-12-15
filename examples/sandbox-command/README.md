# Run one command in a Sandbox

A Sandbox runs a command in an image. This [example](src/lib.rs) uses
the default Python image to evaluate `40 + 2`. It needs no Rust build
inside the Sandbox.

From the repository root, preview the arguments without credentials.

```bash
cargo run -p example-sandbox-command --bin sandbox_command
```

To execute the command, [configure credentials](../../docs/getting-started.md#run-on-modal).
The following command creates the named app `modal-rust-sandbox-example` if
missing, builds or reuses the image and starts a billable Sandbox.

```bash
RUN_REMOTE=1 cargo run -p example-sandbox-command --bin sandbox_command
```

Expect `42`. The process has a 60-second lifetime. The client waits up to
90 seconds and reads at most 4,096 bytes per stream. A local deadline leaves
the remote process running, so the example requests termination if waiting
fails. Use `Sandbox::from_id` to reconnect with a saved ID.

This example covers the initial command. Interactive execution, stdin,
persistent Sandboxes and snapshots are outside this interface.
