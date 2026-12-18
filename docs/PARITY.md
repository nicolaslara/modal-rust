# Porting from Modal Python to modal-rust

Use `modal-rust` for typed Rust functions, ordered fan-out, deployed calls,
stateful handlers and web serving. Keep Python orchestration where you need
multipart uploads or interactive Sandboxes.

**Scope, 2026-12-15.** This compares the user-facing library and command-line
interface in [this checkout](../crates/modal-rust) with the
[Modal Python software development kit (SDK) 1.7.0](https://pypi.org/project/modal/1.7.0/).
The published Rust release 0.1.0-alpha.4 predates the changes described
here. Follow the examples in this checkout to test them. The Rust client
[identifies itself as 1.6.4](../crates/modal-rust-sdk/src/auth.rs).
The scope includes source review and the checks below. The [low-level SDK inventory](../crates/modal-rust-sdk/README.md)
lists implemented operations. A generated protocol method alone does not count.

## Reproduce the comparison

The [conformance example](../examples/python-parity) runs both libraries
against [the same JSON cases](../examples/python-parity/cases-v1.json).
It checks exact integer values, Unicode, a domain error, ordered lists
and repeated calls on one local class instance. The [local comparison workflow](../.github/workflows/python-parity.yml)
uses the pinned Python SDK. The Rust side additionally checks serialized error details.

[Checks on 2026-12-15](../workpads/ergonomics/conformance/knowledge.md)
matched six local cases and five remote cases against both Python 1.7.0
and 1.6.4. Remote calls ran on a development server.

Local checks process lists one element at a time. The optional live mode
uses each SDK's remote `map` and skips local class reuse. It compares final
results and errors. It cannot measure attempt counts, worker placement
or completion order.

Two further devbox probes failed in both Rust and Python 1.6.4.
[Cancellation](../workpads/ergonomics/cancellation/knowledge.md) requires an
input plane region. The [3 MiB round trip](../workpads/ergonomics/blob-payloads/knowledge.md)
requires a blob store reachable from the worker. The shared cases above
do not establish either behavior.

## Calls and results

| Python | Rust | Difference that matters |
| --- | --- | --- |
| `@app.function()` | `#[function]` | Regular handlers are synchronous Rust functions returning `Result`. The macro supports [multiple arguments](../examples/quickstart/src/lib.rs) and [custom structs](../examples/custom-types). |
| `f.local(a, b)` | `app.f(a, b).local()?` | Rust serializes the input and dispatches in process. A panic can unwind into your caller. |
| `f.remote(a, b)` | `app.f(a, b).remote().await?` | Builds from local source in an ephemeral Function on a cache miss. Requires `client`. |
| `Function.from_name(...).remote(...)` | `App::call` or `modal-rust call` | Looks up a deployed Rust entrypoint. The adapter expects an entrypoint name and JSON input. Arbitrary Python functions have a different calling convention. |
| `f.spawn(...)`, `call.get()` | `.spawn().await?`, `.get(None).await?` | Rust uses the [function timeout plus 120 seconds](../examples/background-jobs#waiting-for-a-result) for each wait. An explicit wait duration overrides both. Use `.cancel(false)` to request cancellation. The high-level handle cannot be reconstructed from a call ID. |
| `f.map(...)` | `.map(inputs).await?` | Rust buffers all inputs, submits one batch and collects an ordered vector. A handler error after retries stops collection. |
| `f.map(..., order_outputs=False, return_exceptions=True)` | [`.map_stream(inputs, limit, MapOrder::Completion)?`](reference.md#streaming-maps) | This checkout yields indexed results, including errors. `MapOrder::Input` preserves order. Each item runs as an independent call. Python uses one map call. |
| `f.starmap(...)` | `.starmap(inputs)` | Rust delegates to `map`. Each item must already be a complete input, such as `add::Input { a, b }`. There is no positional tuple expansion. |
| `f.for_each(...)` | `.for_each(inputs).await?` | Rust collects and checks the results before discarding them. |
| `f.spawn_map(...)` | `.spawn_map(inputs).await?` | [Python returns `None`](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/parallel_map.py#L1201-L1207). Rust returns a handle after submission. Its `get` polls index zero. The low-level `ModalClient::get_by_call_raw` accepts a call ID and index. |
| `f.remote_gen(...)`, `@modal.batched` | No equivalent | Use a web server for a streaming web protocol. Ordinary function results are single envelopes. |

Compare Python [Function](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_functions.py),
[FunctionCall](https://modal.com/docs/sdk/py/latest/FunctionCall) and
[parallel map](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/parallel_map.py) with the Rust
[macro](../crates/modal-rust-macros/src/emit.rs), [call handles](../crates/modal-rust/src/function.rs)
and [invocation client](../crates/modal-rust-sdk/src/ops/invoke.rs).

## Where behavior differs

### Collecting a map

A single poll can return only some of the outputs. The Rust client advances
the cursor on each page. Like [Python](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/parallel_map.py#L435-L504),
it keeps the output channel open during collection. After decoding every
result it sends a zero-wait acknowledgement within the remaining deadline.
An indexed `get` leaves other outputs available. The [regression test](../crates/modal-rust-sdk/tests/mock_ops.rs)
returns four results out of order across two pages.

### Concurrent inputs

The Rust client sends `max_concurrent_inputs` and `target_concurrent_inputs`
to Modal. [Synchronous inputs can run on separate Python threads](https://modal.com/docs/guide/concurrent-inputs).
The [run](../crates/modal-rust/src/remote/wrapper.py) and
[deploy](../crates/modal-rust/src/deploy/wrapper.py) adapters allow one caller
at a time to access their runner. The lock covers startup, writing the input,
reading its reply and one-shot fallback. Calls queued in one adapter wait
for each other. Use `.map()` across containers for parallel work.

The [overlap test](../examples/own-runner-bin/tests/overlap.py) pauses the
first caller after writing its request. It checks both replies with a warm
child, during a restart and after recovery. The [output isolation test](../examples/own-runner-bin/tests/stdout.py)
checks that handler logs cannot shift replies between callers on Unix.
Rebuild with this checkout's runtime and redeploy with its adapters to pick
up both protections. See [runner output](reference.md#execution-model).

The published Rust 0.1.0-alpha.4 client serializes calls on one `App`.
In this checkout, [independent calls](../examples/ways-to-call#concurrent-calls)
on one [`App`](../crates/modal-rust/src/app.rs) can overlap. A pending `get`
leaves the client free to submit a new `spawn`. Function setup and publication
remain serialized. This does not change how a container handles inputs.

### Retries and side effects

Like [Python](https://modal.com/docs/guide/retries), Rust supports a retry
count or backoff policy. The run and deploy adapters raise an exception
when a handler returns `Err`. Modal can then retry the **same input**. If the
policy is exhausted, Rust recovers the final `RunnerError::Function`,
including [serializable details](reference.md#execution-model).
Redeploy existing functions to pick up the adapter change.

The client retries [single inputs](../crates/modal-rust-sdk/src/ops/input_retry.rs)
and [mapped inputs](../crates/modal-rust-sdk/src/ops/map_retry.rs) only when
Modal delegates synchronous retries. Each mapped input has its own retry
budget and timer. While one input waits, the client keeps polling the others.
[Backoffs can overlap](../crates/modal-rust-sdk/tests/mock_input_retry.rs)
even when failures arrive on separate pages. All waits count toward the map
deadline. The [offline example](../examples/retries) checks recovery and exhaustion.
Local calls run once. Web endpoints keep their HTTP error responses.

Make side effects safe to repeat. A lost enqueue response can cause a
[transport retry](../crates/modal-rust-sdk/src/ops/transport.rs).
A broken pipe or empty reply can also make the adapter replay a request
in a fresh process. Dropping a future or reaching a local poll deadline
does not cancel the remote operation. Use [`call.cancel(false)`](../examples/background-jobs)
to request cancellation on a backend with input plane support. Passing `true` may interrupt other inputs in the
same containers. Each unary request carries its own idempotency key across
transport retries. Deduplication depends on the server honoring that key.

### Scheduled functions

[Python requires a callable that accepts zero arguments](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_functions.py#L720-L722).
Rust requires a zero-argument function or a method taking only `&self`.
Deploying `Cron` or `Period` binds a [timer adapter](../crates/modal-rust/src/deploy/schedule.py)
to each named function. A tick supplies `{}` to the Rust runner. Explicit
calls still use the same function name. A one-off `run` does not set a schedule.

On 2026-12-15 a development deployment of the [weekly report](../examples/scheduled-job)
with a one-minute cron logged 12 events before the first explicit call.
The explicit call returned the same total. This checks cron dispatch.
The period adapter is covered offline.

### Function payloads

This checkout follows [Python's input size check](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_utils/function_utils.py#L612-L624)
for synchronous and asynchronous calls, including each map input. Both
clients download blob-backed results. Rust buffers the bytes and supports
single-part uploads. The published 0.1.0-alpha.4 release only supports
inline function payloads. See [limits and defaults](reference.md#function-payloads)
and the [public client tests](../crates/modal-rust-sdk/tests/mock_blob_payloads.rs).

Rust uses the control plane for invocation and lacks
Python's [input-plane attempt routing](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_functions.py#L353-L460).

## Function configuration

Of **33** keyword parameters with public names on Python's
[`App.function`](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/app.py#L900-L937), **15** have an argument of the same
name on Rust's [`#[function]`](../crates/modal-rust-macros/src/args.rs).
The count includes deprecated `max_inputs` and excludes the private
`_experimental_restrict_output`. It measures accepted names only.
The tables distinguish configuration from execution.

| Shared names | Rust behavior |
| --- | --- |
| `name`, `timeout` | Entrypoint name and timeout in seconds. Python defaults to 300 seconds. Rust defaults to 1,800 on run and 300 on deploy. |
| `min_containers`, `max_containers`, `buffer_containers`, `scaledown_window` | Static autoscaling. No live `update_autoscaler` method. |
| `cpu`, `memory` | Scalar requests only. No request/limit pairs. |
| `gpu` | One type with optional count such as `"H100:4"`. No ordered list of alternatives. |
| `image` | Registry base, Rust toolchain, apt, pip and shell steps. Run can vary images per function. Deploy uses the first declared image in the plan for all entries. |
| `secrets`, `env` | Named secrets with one shared `required_keys` list. Inline string pairs create a named secret if missing. No dotenv or host environment import helper. |
| `volumes` | Named mounts only. No bucket mounts or per-mount read-only options. |
| `retries` | Count or backoff policy. [Retries apply to handler errors](#retries-and-side-effects). |
| `schedule` | [Deploy a zero-argument function](#scheduled-functions) with `Cron` or `Period`. |

| Python names absent on Rust `#[function]` | Scope |
| --- | --- |
| `serialized`, `allow_pickle`, `include_source`, `is_generator` | Python defaults to `serialized=False`. Rust always registers a file-based Python adapter, uploads Cargo-scoped source and runs a compiled binary. |
| `startup_timeout`, `enable_memory_snapshot` | Rust supports the former on `#[web_server]` and the latter on `#[cls]`. |
| `cloud`, `region`, `routing_region`, `nonpreemptible`, `ephemeral_disk` | No corresponding placement or disk controls. |
| `proxy`, `block_network`, `restrict_modal_access`, `i6pn` | No corresponding network or access controls. |
| `single_use_containers`, `max_inputs`, `experimental_options` | No corresponding lifecycle or experimental controls. |

Rust also has `cache`, `required_keys` and the two
[concurrency settings](#concurrent-inputs). These are outside this count.
See the [configuration reference](reference.md) for units and CLI overrides.

## Classes, web serving and data

| Python area | Rust support | Remaining gaps |
| --- | --- | --- |
| [Classes](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/cls.py) and [lifecycle](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_partial_function.py) | [`#[cls]`](../examples/stateful-class), `#[enter]` and `#[method]`. State lives in a runner process. Each method deploys separately. | No class parameters, `#[exit]` or native class binding. No shared state guarantee across methods. |
| [Memory snapshots](https://modal.com/docs/guide/memory-snapshots) | [Deployed classes](../examples/snapshot-class) can prime state before CPU snapshot capture. | No GPU restore hook. Initialization can run again. |
| [Web functions](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_partial_function.py) | [`#[endpoint]`](../examples/web-endpoint) exposes a JSON handler with optional proxy authentication. [`#[web_server]`](../examples/burn-lm-bench) exposes a port. Both preserve [distinct entrypoint names](../examples/web-endpoint#entrypoint-names). | Deployed endpoints use HTTP only. No temporary `modal serve` URL, custom domain setting or Python web application adapters. |
| [Images](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_image.py) | [Image builder](../crates/modal-rust-sdk/src/ops/image/render.rs) provisions Python, build context and ordered commands. | No Dockerfile importer, private registry helpers, Python dependency-file builders or `run_function`. |
| [Volume](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/volume.py) | [V2 Volume](../crates/modal-rust/src/volume.rs) uploads files and directories. Download a whole file with `read_file` or stream to an asynchronous writer with `read_file_into`. | No high-level listing, commit/reload, rename, copy or delete. The low-level client can delete a Volume by id. |
| [Dict](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/dict.py) | [Named Dict](../crates/modal-rust/src/dict.rs) with string keys, batch update, streaming keys/values/items, get, put, put-if-absent, pop, contains, length, clear and delete. | No ephemeral lifecycle. |
| [Queue](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/queue.py) | [Named Queue](../crates/modal-rust/src/queue.rs) with partitions, expiry, single and batch put/get, length, clear and delete. | No non-destructive iteration, ephemeral lifecycle or configurable wait when full. |
| [Sandbox](https://modal.com/docs/sdk/py/latest/Sandbox) | [Launch an initial command](../examples/sandbox-command), attach by ID, poll, wait, read stdout and stderr, request termination. | No interactive `exec`, input stream, snapshot, persistent Sandbox or filesystem interface. |
| Platform management | CLI covers `doctor`, `run`, `deploy`, `call` and `volume put`. | No typed Cluster, tunnel, proxy, app administration, log tail, metrics or call graph support. |

Python `from_name` defaults to lookup for Dict, Queue and Volume. Rust
`from_name` **creates missing objects**. Use `lookup` to require an existing object.

**Check the scope before clearing a Queue.** Python `q.clear()` clears
the default partition. In Rust, `q.clear_partition()` clears that partition
and an unscoped `q.clear()` removes items across **all** partitions.
See [storage operations](reference.md#storage-and-credentials).

Dict and Queue support [Python-compatible plain data](../crates/modal-rust-sdk/src/pickle.rs).
Arbitrary pickled Python objects are outside that contract.
Dict matches Python's protocol 4 key encoding across the 65,536 UTF-8 byte
boundary. If older Rust clients wrote keys that large, follow the
[large key migration example](../examples/dict-kv#upgrading-large-keys).

## Priorities

1. Extend uploads to multipart transfers.
2. Reduce the number of requests for streaming maps and broaden object support.

The [roadmap](ROADMAP.md) tracks acceptance criteria. The
[execution model](reference.md#execution-model) explains which work runs
locally, in the image build and inside the Function.
