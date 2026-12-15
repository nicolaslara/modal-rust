# fan-out-map

Estimate the reading time of three documents. Use `.map()` to submit
one batch and receive readings in input order, or `.map_stream()` to
check each reading as it arrives.

## Run it

A single invocation (one document):

```bash
cd examples/fan-out-map
modal-rust run analyze --input '{"title":"doc","body":"the quick brown fox"}'
```

Expected output:

```json
{"ok":true,"value":{"title":"doc","words":4,"minutes":1}}
```

Note: `analyze` requires `--input` with `title` and `body` fields. The CLI
validates the input shape locally and fails fast (without calling Modal) if it
does not match.

Run the driver locally without credentials.

```bash
cargo run -p example-fan-out-map --bin fan_out_map
```

## Streaming results

The [driver](src/bin/fan_out_map.rs) sets `MapOrder::Completion` and keeps
up to two independent calls in flight. It uses each input index to check
the returned reading and reports individual errors before checking the
total. Set `MapOrder::Input` to preserve document order.

With Modal credentials, compare the local results with a remote batch or
a remote stream. Both commands run CPU functions and may incur charges.

```bash
RUN_REMOTE=1 cargo run -p example-fan-out-map --bin fan_out_map
RUN_REMOTE=1 cargo run -p example-fan-out-map --bin fan_out_map -- --stream
```

Look for three readings in any order, including `input 0 -> 8 words`,
then `streamed 3 documents`. To check both orderings,
per-item errors and the submission limit against a loopback mock, run
this command from the repository root.

```bash
cargo test -p modal-rust --test map_stream
```

## Prereqs

Modal credentials configured (`modal token new`). Run `modal-rust doctor --rust`
to check your environment first.
