# Retry a failed fetch

[`fetch`](src/lib.rs) uses `#[function(retries = 2, max_containers = 1)]`.
The same input can run up to three times under this policy. The
[simulated service](src/downstream.rs) counts requests by resource. Set
`failures` to the number of times it should fail before returning data.

Run the example tests offline from the repository root.

```bash
cargo test -p example-retries
```

The [manifest test](tests/manifest.rs) checks the policy. The
[invocation tests](tests/invocation.rs) run the registered handler through
a mock control plane. They compare the input bytes on every retry, check
the attempt counts and inspect the final structured error. In the mapped
case, the healthy input arrives on a separate page while the failed input
waits for its retry. The client collects that result and retries only the
failed input.

| Call | `failures` | Expected outcome |
| --- | --- | --- |
| `.remote()` | 1 | Success on attempt 2 |
| `.map()` | 2 | Success on attempt 3. The other input runs once. |
| Either | 3 | `RunnerError::Function` with the resource and attempt 3 in `details` |

With [credentials and the CLI](../../docs/getting-started.md#run-on-modal),
try a transient failure on Modal.

```bash
modal-rust run fetch --project examples/retries --input '{"resource":"db","failures":1}'
```

When both attempts reach the same persistent runner, expect this result.

```json
{"ok":true,"value":{"resource":"db","attempt":2}}
```

The simulator stores counters in one process and clears them after a success.
Use distinct resource names for independent calls. One-shot runners and
replacement workers start with fresh counters. In production, keep durable
state outside the worker and make [side effects safe to repeat](../../docs/PARITY.md#retries-and-side-effects).

## Handler errors

A failed fetch includes the resource and attempt number in `details`. Both
`run` and `deploy` send these fields in a Modal exception so the input can
be retried. Keep sensitive data out of both the message and the details.
At 2 MiB including the exception tag, the adapter shortens the message and
drops the details and backtrace. Handle missing details when logging failures.

The [adapter tests](tests/handler_contract.rs) run both wrappers with Python 3
and send the results through the Rust client using a mock. Run them offline
with `cargo test -p example-retries --test handler_contract`.
