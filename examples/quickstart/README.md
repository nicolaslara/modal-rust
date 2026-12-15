# Add two integers

The [library](src/lib.rs) uses `#[function]` to expose `add(a, b)`. The
command-line interface (CLI) generates the runner. Run the following commands
from the repository root.

## Test locally

```bash
cargo test -p quickstart --test local
```

Look for `typed_local_add_returns_5 ... ok`. The [test](tests/local.rs) calls
`app.add(2, 3).local()` and checks the result without a Modal account.

## Run on Modal

[Configure credentials](../../docs/getting-started.md#run-on-modal) first.
This command uploads the project and uses billable compute.

```bash
cargo run -p modal-rust-cli -- run add --project examples/quickstart --input '{"a":2,"b":3}'
```

```json
{"ok":true,"value":5}
```

To build the same example in your own crate, follow the
[getting started guide](../../docs/getting-started.md).
