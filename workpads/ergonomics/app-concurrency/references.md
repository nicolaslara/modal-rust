# Sources checked on 2026-12-15

- [Invocation client](../../../crates/modal-rust-sdk/src/client.rs) shares a
  multiplexed connection across clones and stores image builder metadata.
- [Publication](../../../crates/modal-rust/src/control_plane.rs) replaces the
  full entrypoint set on each update.
- [Overlap tests](../../../crates/modal-rust/tests/app_concurrency.rs) exercise
  the [app facade](../../../crates/modal-rust/src/app.rs) against a local mock.
- [Driver](../../../examples/ways-to-call/src/bin/ways_to_call.rs) joins
  a spawned result with a separate typed remote call.
