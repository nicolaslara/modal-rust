# modal-rust

Write a Rust function, test it locally, then run or deploy it on
[Modal](https://modal.com). The command-line interface (CLI) generates the
runner. A Python adapter runs **inside Modal**. You only need Rust and Cargo
on your machine.

**Alpha.** This is a third-party project. Before using it with real traffic,
review the [invocation limits](#before-deploying) and the
[Python software development kit (SDK) comparison](docs/PARITY.md).

## Try it locally

From the repository root, run the [quickstart](examples/quickstart) with
[Rust](https://rustup.rs/). No Modal account is required.

```bash
cargo test -p quickstart --test local
```

Look for `typed_local_add_returns_5 ... ok`. The test calls
`app.add(2, 3).local()` and checks that it returns `5`.

This is the function in [`src/lib.rs`](examples/quickstart/src/lib.rs).

```rust quickstart
use modal_rust::function;

#[function]
pub fn add(a: i64, b: i64) -> anyhow::Result<i64> {
    Ok(a + b)
}
```

For a new project, use these dependencies. The [quickstart manifest](examples/quickstart/Cargo.toml)
uses the local checkout of `modal-rust`. Serde derives the input type and
`anyhow` supplies the return type.

```toml
[dependencies]
modal-rust = "=0.1.0-alpha.4"
serde = { version = "1", features = ["derive"] }
anyhow = "1"
```

The [getting started guide](docs/getting-started.md) walks through creating
your own crate, installing `modal-rust-cli` and calling the function from Rust.

## Run the same function on Modal

Configure `~/.modal.toml` or set both `MODAL_TOKEN_ID` and `MODAL_TOKEN_SECRET`.
This command uses billable compute and may create a build cache Volume.
Run it from the repository root.

```bash
cargo run -p modal-rust-cli -- run add --project examples/quickstart --input '{"a":2,"b":3}'
```

The input keys match the argument names. The CLI writes the result to standard output.

```json
{"ok":true,"value":5}
```

## Choose how to run

| Goal | CLI or Rust | Where compilation happens |
| --- | --- | --- |
| Test a handler | `.local()` | Cargo builds locally. The handler runs in your process. |
| Try a source change | `run` or `.remote()` | An ephemeral Modal Function builds the runner on a [cache miss](docs/reference.md#run-build-cache). |
| Publish a version | `deploy` or `App::deploy_with` | The image build compiles the runner for a persistent app. |
| Invoke that version | `call` or `App::call` | The container executes `/app/modal_runner`. No source upload or Cargo build. |

The CLI normally builds a local runner for discovery before `run` or `deploy`.
For Linux-only dependencies, see [`--remote-describe`](docs/reference.md#function-discovery).

The default library supports authoring and `.local()`. Enable
[`client`](docs/getting-started.md#call-from-another-rust-module) when your
Rust code talks to Modal or inspects a dry run. The CLI already enables it.

In this checkout, [one connected `App`](docs/reference.md#rust-calls)
can submit work while another call waits for a result. The published
0.1.0-alpha.4 serializes calls through one app.

[Mapped retries](docs/PARITY.md#retries-and-side-effects) wait independently.
The client keeps collecting other results during each wait.

## Before deploying

- **Use separate containers for parallel execution.** Each adapter handles
  [one runner request at a time](docs/PARITY.md#concurrent-inputs).
- **Rebuild and redeploy to isolate handler logs.** Use this checkout for
  both the CLI and the app's Rust dependencies. The published 0.1.0-alpha.4
  runner can mistake printed output for a [reply](docs/reference.md#execution-model).
- **Make writes safe to repeat.** [Retries](examples/retries) can run the
  same input again after a handler returns `Err`. A lost reply can also cause a replay.
  Keep secrets out of [error messages and details](examples/retries#handler-errors).
- **Size your inputs.** This checkout [uploads large arguments and downloads
  blob results](docs/reference.md#function-payloads). Payloads must fit in
  memory. The published 0.1.0-alpha.4 client requires inline payloads.
- **Check existing Dict keys.** If you wrote keys of 65,536 bytes or more
  with an older Rust client, [copy them before upgrading](examples/dict-kv#upgrading-large-keys).
- **Review every entrypoint.** [Deploy](docs/getting-started.md#deploy-and-call)
  publishes the entire manifest. Web endpoints are public by default.
- **Cancel explicitly.** For [background jobs](examples/background-jobs#waiting-for-a-result),
  `get(None)` waits up to the function timeout plus 120 seconds. Ending the
  wait leaves the job running.
- **Check the limitations** on [payloads and wait deadlines](crates/modal-rust-sdk/README.md#known-invocation-limits).
- **Schedule zero-argument functions.** Deploying a [scheduled job](examples/scheduled-job)
  activates recurring, billable calls. Use `run` for a single invocation.

## Two more examples

Both examples use the same library dependencies above. The commands exercise
the handlers locally without a graphics processing unit (GPU) or public deployment.

<details>
<summary>Reuse a model across calls with a stateful class</summary>

[`stateful-class`](examples/stateful-class/src/lib.rs) imports `modal_rust::cls`.
`#[enter]` initializes state for one runner process. Each method deploys as a
separate Function, so never rely on sharing state between methods.

```bash
cargo test -p stateful-class --test local
```

```rust cls
pub struct Embedder {
    model: Model,
}

#[cls(gpu = "T4", timeout = 600)]
impl Embedder {
    /// Initialize once per runner process.
    #[enter]
    fn load() -> anyhow::Result<Self> {
        Ok(Embedder {
            model: Model::load(),
        })
    }

    /// Override the GPU while inheriting the class timeout.
    #[method(gpu = "A10G")]
    fn embed(&self, text: String) -> anyhow::Result<Vec<f32>> {
        Ok(self.model.embed(&text))
    }

    #[method]
    fn dim(&self) -> anyhow::Result<usize> {
        Ok(self.model.dim())
    }
}
```

</details>

<details>
<summary>Accept a POST request and return a summary</summary>

[`web-endpoint`](examples/web-endpoint/src/lib.rs) imports `modal_rust::endpoint`
and Serde's `Serialize` and `Deserialize`. The local test calls the handler.
After deployment, send requests to its web address. Use
`requires_proxy_auth = true` to require Modal proxy credentials. A manifest can
use [distinct names](examples/web-endpoint#entrypoint-names) such as `api-v1`,
`api.v1` and `api_v1` in the same deployment.

```bash
cargo test -p web-endpoint --test local
```

```rust endpoint
#[derive(Debug, Serialize, Deserialize)]
pub struct Summary {
    /// The selected sentences, joined in their original order.
    pub summary: String,
    /// How many sentences the summary kept.
    pub sentences_kept: usize,
    /// How many sentences the input text held.
    pub sentences_total: usize,
    /// How many words the input text held.
    pub words_total: usize,
}

/// Return up to `max_sentences` sentences in their original order.
#[endpoint(method = "POST")]
pub fn summarize(text: String, max_sentences: usize) -> anyhow::Result<Summary> {
    anyhow::ensure!(max_sentences > 0, "max_sentences must be at least 1");
    let sentences = extractive::split_sentences(&text);
    anyhow::ensure!(
        !sentences.is_empty(),
        "text holds no sentences to summarize"
    );
    let picked = extractive::pick_top(&sentences, max_sentences);
    Ok(Summary {
        sentences_kept: picked.len(),
        sentences_total: sentences.len(),
        words_total: extractive::word_count(&text),
        summary: picked.join(" "),
    })
}
```

</details>

## Documentation

| I want to… | Start here |
| --- | --- |
| Build my first app | [Getting started](docs/getting-started.md) |
| Configure resources, images or caching | [Command and configuration reference](docs/reference.md) |
| [Upload](examples/volumes#upload-from-the-host) or download a Volume file, stream a Dict or partition a Queue | [Storage and credentials](docs/reference.md#storage-and-credentials) |
| Handle results as they arrive, with a limit on active calls | [Streaming maps in this checkout](docs/reference.md#streaming-maps) |
| Run an isolated command | [Sandbox example](examples/sandbox-command) and [lifetime and output limits](docs/reference.md#sandboxes) |
| Read a Queue batch larger than 4 MiB | [Batch read example](examples/queue-pipeline#reading-several-items-at-once) |
| Port a Python workload | [Python SDK comparison](docs/PARITY.md) and [shared test cases](examples/python-parity) |
| Explore GPU workloads, fan-out and data sharing | [Example index](examples/README.md) |
| Understand the runner and client | [Execution model](docs/reference.md#execution-model) and [Rust SDK](crates/modal-rust-sdk/README.md) |
| Contribute | [Roadmap](docs/ROADMAP.md) and [verification commands](scripts/ci-gate.sh) |

Before submitting a change, run `bash scripts/ci-gate.sh` from the repository root.
It checks the [quickstart without the client feature](tests/light-consumer/light.rs)
and runs the [offline examples](scripts/check-examples.sh). It verifies that the remote
command matches the live test and skips calls to Modal.

## License

MIT or Apache-2.0, at your option.
