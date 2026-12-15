# Configure retries

`#[function(retries = 5)]` attaches a retry policy to `fetch`. Run the
[manifest test](tests/manifest.rs) from the repository root to inspect the
planned count without contacting Modal.

```bash
cargo test -p example-retries --test manifest
```

The caller supplies `attempt`. Values 1 and 2 produce an error. Values from
3 onward succeed. Repeating the same input produces the same result.

**A Rust `Err` alone does not trigger a Modal retry.** The adapter returns
the error envelope as a successful response. The client can retry certain
failures reported by Modal, but it never increments `attempt` for you.
See [how retries work](../../docs/PARITY.md#retries-and-side-effects).

With [credentials and the CLI](../../docs/getting-started.md#run-on-modal),
try a single successful input on Modal.

```bash
modal-rust run fetch --project examples/retries --input '{"resource":"db","attempt":3}'
```

```json
{"ok":true,"value":{"resource":"db","attempt":3}}
```
