# queue-pipeline

The [producer](src/lib.rs) enqueues numbers in the `collatz` partition of
`queue-pipeline-jobs` and sets an expiry of one hour after the last put.
The consumer drains that partition and computes Collatz stopping times.
Jobs in the default partition remain available to other consumers.
Run `cargo test -p example-queue-pipeline --test mock_queue` from the
repository root to check this behavior offline.

The timeout convention (Python's `get(block=True, timeout=..)` without the
boolean): `None` blocks forever, `Some(d)` waits ~`d` then yields `None`,
`Some(Duration::ZERO)` is one non-blocking poll. The consumer uses `Some(d)` as
an IDLE timeout — "stop once the queue stays empty for `d`" — the standard way
to drain a finite batch. Blocking gets never ride one gRPC deadline: the SDK
polls with per-RPC caps, mirroring the Python client.

Queue handles are orchestration (they open a gRPC client), so this lib carries
`modal-rust` with `features = ["client"]` in `[dependencies]` — same as
`examples/orchestrate`, unlike the pure decorator examples.

## Run it

The consumer (`drain_jobs`) and the producer (`put_many`) are two halves: the
consumer is the `#[function]`, the producer is caller-side code. So running
`drain_jobs` against an **empty** queue is well-defined but returns zeros
(`{"jobs":0,...}`) — it blocks `idle_ms`, finds nothing, and exits. Populate the
queue first, then drain it:

```bash
cd examples/queue-pipeline
cargo run -p example-queue-pipeline --bin produce       # 1. enqueue [27, 6, 97, 9]
modal-rust run drain_jobs --input '{"idle_ms":2000}'    # 2. drain the named Queue
```

Expected output from step 2 (the consumer drains the four jobs FIFO):

```json
{"ok":true,"value":{"jobs":4,"total_steps":256,"max_steps":118}}
```

A Python producer can use
`q.put_many([27, 6, 97, 9], partition="collatz", partition_ttl=3600)`
with the same Queue. Use a dedicated environment for the live driver.
Its cleanup deletes the entire named Queue, including other partitions.

To see the **full producer + consumer pipeline in one process** (produce here,
drain in a container, then delete the demo Queue), use the driver instead:

```bash
RUN_REMOTE=1 cargo run -p example-queue-pipeline --bin queue_pipeline   # live pipeline
cargo run -p example-queue-pipeline --bin queue_pipeline                # offline: local stopping times
cargo test -p example-queue-pipeline                                    # offline FIFO + idle timeout vs mock
```

Offline driver output:

```
local stopping times (what drain_jobs computes per job):
  local: 27 -> 111 steps
  local: 6 -> 8 steps
  local: 97 -> 118 steps
  local: 9 -> 19 steps
local: 4 jobs, 256 total steps
(skipping live produce + remote drain — set RUN_REMOTE=1 with Modal credentials to run it)
```

## The Python interop boundary (by design)

Queue items ride the wire as restricted pickle, matching Modal's own Go/JS
clients — so **plain data interops with Python**: a Python producer can feed
this consumer with just `q.put(27, partition="collatz")`, and values round-trip for str/int/float/
bool/bytes/lists/dicts/structs-as-dicts (a Rust struct reads as a Python dict).

Pickled **Python custom classes/functions do NOT interop**: reading one from
Rust fails with a typed codec error — never a panic, never a silent `None`.
`get_raw`/`put_raw` are the bring-your-own-codec escape hatch.

## Reading several items at once

The [offline batch example](tests/mock_queue.rs) puts five 900 KiB strings
in a named partition and reads all five in order with one `get_many` call.
Run it from the repository root.

```bash
cargo test -p example-queue-pipeline --test mock_queue read_large_inputs_in_one_batch
```

`get_many` returns up to the number requested. It waits only for the first
item if you specify a positive timeout. Each [Queue partition](https://modal.com/docs/sdk/py/latest/Queue)
holds up to 5,000 items and 64 MiB total, with at most 1 MiB per serialized
item. Budget memory for the encoded batch and decoded values. See the
[storage reference](../../docs/reference.md#storage-and-credentials)
for expiry and clearing rules.
