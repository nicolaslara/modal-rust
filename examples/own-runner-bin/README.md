# own-runner-bin

The escape hatch: a macro crate that ships its **own** one-line
`src/bin/modal_runner.rs` (`modal_rust::modal_runner!(crate);`) — for when you
want to wrap startup. The `modal-rust` CLI auto-detects this bin and uses it as-is
instead of generating one, so `modal-rust run` works normally. `extract_metrics`
aggregates a batch of log lines.

## Run it

```bash
cd examples/own-runner-bin
modal-rust run extract_metrics --input '{"lines":["INFO source=web ok","ERROR source=db fail","INFO source=web ok"]}'
```

Expected output (shape):

```json
{"ok":true,"value":{"total":3,"errors":1,"busiest_source":"web"}}
```

You can also drive the bin directly:
`cargo run --bin modal_runner -- --entrypoint extract_metrics --input-json '{...}'`.

## Prereqs

Modal credentials configured (`modal token new`). Run `modal-rust doctor --rust`
to check your environment first.

## Check overlapping requests locally

Run this from the repository root with Python 3 available.

```bash
cargo test -p own-runner-bin --test overlap
```

The test starts the Rust binary in serve mode. Two callers submit different
log sources to each Python adapter. The test checks that each caller gets its
own source when the child is warm, when it exits and after it restarts.

## Check handler logging on Unix

Use `eprintln!` for diagnostics, including startup logs written before the
runner starts. From the repository root, run the regression with Python 3.

```bash
cargo test -p own-runner-bin --test stdout
```

A test-only handler prints ordinary text and a valid-looking reply, then
starts a child process that prints another line. The test checks the three
replies on both adapters, the one-shot output and recovery after a bad frame.
