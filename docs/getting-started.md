# Run your first Rust function on Modal

Build a library that adds two integers. First test it on your machine, then
run the same function on Modal. The final step creates a persistent deployment.

You need [Rust and Cargo](https://rustup.rs/). This guide uses Rust 1.100.0 and
`modal-rust` 0.1.0-alpha.4. You can finish the local test without a Modal account.
Cargo needs network access to download dependencies on a fresh machine.

## Create the library

In a directory **outside** this repository, create a new crate.

```bash
cargo new --lib my-app
cd my-app
```

Replace the empty `[dependencies]` section of `Cargo.toml` with this one.

```toml
[dependencies]
modal-rust = "=0.1.0-alpha.4"
serde = { version = "1", features = ["derive"] }
anyhow = "1"
```

Replace `src/lib.rs` with the function and its test.

```rust
use modal_rust::function;

#[function]
pub fn add(a: i64, b: i64) -> anyhow::Result<i64> {
    Ok(a + b)
}

#[test]
fn adds_locally() {
    let app = modal_rust::App::local();
    assert_eq!(app.add(2, 3).local().unwrap(), 5);
}
```

```bash
cargo test --lib
```

Look for `test adds_locally ... ok`. The test exercises the generated method,
including serialization and dispatch. Calling `add(2, 3)` directly would only
test the arithmetic.

The macro derives an input struct with fields `a` and `b` using Serde.
`anyhow` supplies this example's error type. The macro also generates the
`AddCall` trait in the same module. In a separate binary or integration test,
import `my_app::AddCall` to use `app.add(...)`.

## Run on Modal

Install the command-line interface (CLI) from the separate
[`modal-rust-cli` crate](https://crates.io/crates/modal-rust-cli).

```bash
cargo install modal-rust-cli --version 0.1.0-alpha.4 --locked
```

Use an existing `~/.modal.toml` profile or set both `MODAL_TOKEN_ID` and
`MODAL_TOKEN_SECRET` in your shell. See [Modal credentials](https://modal.com/settings/tokens).
Keep tokens out of code, input files and shell history.

From `my-app`, check the toolchain and credential presence locally.
`doctor` does not contact Modal or validate the token with the service.

```bash
modal-rust doctor --rust
```

The next command uploads source and uses billable compute. It can also create a
persistent build cache on a Modal Volume.

```bash
modal-rust run add --input '{"a":2,"b":3}'
```

Expect one result on standard output. Compilation and progress messages go to
standard error.

```json
{"ok":true,"value":5}
```

The CLI generates a temporary runner and normally builds it locally to discover
your functions. Modal builds the Linux executable **inside the Function** on
a cache miss. Edit `a + b` and run the command again to try a change. Restore
the addition before continuing.

## Deploy and call

Choose an unused app name in your Modal environment. Replace `my-rust-add` in
both commands if needed. Deploying to an existing name can update that app.
Review every registered function first. **Deploy publishes all entries in the
manifest**, including any web endpoints.

```bash
modal-rust deploy add --app my-rust-add
modal-rust call add --app my-rust-add --input '{"a":40,"b":2}'
```

Expect `deployed: my-rust-add` and then `{"ok":true,"value":42}`.
The image build compiles the runner. `call` invokes that binary without reading
the local source or running Cargo. Local edits take effect on the next deploy.

The deployment persists after your terminal closes. To stop the demo, select
the app in the [Modal dashboard](https://modal.com/apps) and stop it.
The build cache is a separate Volume and may be shared by other projects.

## Call from another Rust module

The CLI already includes the network client. If your own code needs
`App::connect`, `.remote()`, `.spawn()`, `.map()`, deployment or offline request
planning, enable the library's `client` feature. Replace the `modal-rust` line
under `[dependencies]` for a library or binary. If only tests use it, keep
the original dependency and add this line under `[dev-dependencies]`.

```toml
modal-rust = { version = "=0.1.0-alpha.4", features = ["client"] }
```

For example, save this as `tests/remote.rs`. The test is opt-in because it
creates an ephemeral app and runs on Modal. Add Tokio under
`[dev-dependencies]` for the async test.

```toml
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

```rust
use modal_rust::App;
use my_app::AddCall;

#[tokio::test]
#[ignore = "uses Modal credentials and compute"]
async fn adds_remotely() -> anyhow::Result<()> {
    let app = App::connect("my-rust-dev").await?;
    assert_eq!(app.add(2, 3).remote().await?, 5);
    Ok(())
}
```

```bash
cargo test --test remote -- --ignored
```

`.remote()` runs the current project. To invoke a deployment by name, use
`App::call` with `my_app::add::Input { a: 2, b: 3 }`. See the
[deploy and call example](../examples/deploy-and-call) for the full program.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| Cargo cannot find a binary in `modal-rust` | Install `modal-rust-cli`. Keep `modal-rust` in the library dependencies. |
| `no method named add` | Bring `my_app::AddCall` into scope. A single custom input struct uses [named dispatch](../examples/custom-types) instead. |
| `requires the client feature` or `NotConnected` | Check the dependency section above, then use `App::connect` for online calls. |
| `decode_error` | Match the argument names and types. Use `{"a":2,"b":3}` for `add`. |
| The local build needs Linux libraries | Use [remote discovery or a manifest](reference.md#function-discovery). |
| The first run times out or runs out of memory | The Function's limits include compilation. Check the build logs, increase resources or move the build to deploy. |
| A panic terminates the runner | Keep `panic = "unwind"` in the release profile. The runner can only catch unwinding panics. |

[Command and configuration reference](reference.md) · [Python SDK comparison](PARITY.md) · [More examples](../examples)
