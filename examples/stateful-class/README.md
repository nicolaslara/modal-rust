# Reuse an embedding model

[`Embedder`](src/lib.rs) uses `#[enter]` to initialize a model once per
runner process. Its [model](src/embedding.rs) hashes character trigrams into
eight dimensions. It needs no downloads or accelerator hardware.
The command-line tool generates the runner from this library. Only the
[custom runner example](../own-runner-bin) ships a binary named `modal_runner`.

## Test locally

From the repository root, run the [local tests](tests/local.rs).

```bash
cargo test -p stateful-class --test local
```

`enter_runs_once_across_many_local_calls` checks that `embed` and `dim`
reuse one model in the test process. It also checks the vector's width
and normalization.

## Run on Modal

**Both commands request billable graphics processing units (GPUs).**
The class requests a T4. The `embed` method overrides it with an A10G.
The [manifest test](tests/manifest.rs) checks this configuration offline.

```bash
modal-rust run Embedder.dim --project examples/stateful-class --input '{}'
modal-rust run Embedder.embed --project examples/stateful-class --input '{"text":"hello"}'
```

The first command returns `{"ok":true,"value":8}`. The second returns an
eight-element vector. Each command creates a separate ephemeral app.

## Deploy and reuse state

Choose an unused app name. Deploy publishes both methods. This call uses
the binary compiled during the image build.

```bash
modal-rust deploy Embedder.embed --project examples/stateful-class --app modal-rust-stateful-class
modal-rust call Embedder.embed --app modal-rust-stateful-class --input '{"text":"hello"}'
```

Each method gets a separate Function. An initialized runner can reuse its
model across calls. A restart or another container can trigger a new load.
Calls to different methods have no shared-state guarantee.

For expensive loads, keep model files on a [Volume](../volumes).
A deployed class can also [snapshot initialized CPU state](../snapshot-class).
Each container must be able to initialize without a snapshot.
