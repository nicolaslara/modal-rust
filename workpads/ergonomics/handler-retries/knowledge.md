# Handler retries, 2026-12-15

The runner still emits one envelope. For `function_error` the adapters
raise an exception with a versioned prefix in `repr`. The Rust client
inspects only terminal failures and validates the tagged envelope. A
normal success value containing the same text stays a success. The
web handler dispatches directly so it retains its HTTP mapping.

A single component owns each retry. Modal can delegate synchronous
retries to the client. The map client retains each original input only
in that case. Per-index attempt numbers reject duplicates and remain
distinct from the retry budget. A replacement token follows each
retried map input. Internal failures retry immediately without using
the user budget, matching the Rust unary client.

Modal trims long exceptions. The adapters shorten errors at 2 MiB,
including the tag, before raising. They mark omitted details in the
message. A malformed or truncated remote error remains a client error.
The simulated downstream counter requires a warm process for recovery.

Offline checks on `Nicolass-MacBook-Pro.local`

- `cargo test --locked -p modal-rust-sdk -p modal-rust -p example-retries`
  passed 395 tests, including five example invocation cases and the policy manifest.
- `python3 crates/modal-rust/src/remote/wrapper_test.py` passed 14 tests.
- `python3 crates/modal-rust/src/deploy/wrapper_test.py` passed 12 tests.
- The [invocation tests](../../../examples/retries/tests/invocation.rs) use a
  real registered handler and a mock control plane. They compare each
  retry with the exact originally submitted bytes. The retryable unary
  input recovered on attempt two and the mapped input on attempt three.
  Both exhausted cases preserved the structured error on attempt three.
- No live calls were made from the laptop.
- `cargo fmt --check` and `git diff --check` passed.
- `cargo clippy --locked -p modal-rust-sdk -p modal-rust -p example-retries --all-targets -- -D warnings` passed.
- `cargo clippy --locked -p modal-rust -p modal-rust-macros -- -D warnings` passed.

Live devbox checks reported by the integration agent

- `modal-rust run fetch --project examples/retries --input '{"resource":"db","failures":1}'`
  returned `{"ok":true,"value":{"attempt":2,"resource":"db"}}`.
- `modal-rust run fetch --project examples/retries --input '{"resource":"down","failures":3}'`
  exited nonzero with `function_error` and `details` containing `attempt: 3` and `resource: "down"`.
- These checks cover unary run calls on the devbox. Mapped, deployed and
  one-shot behavior were checked offline.
