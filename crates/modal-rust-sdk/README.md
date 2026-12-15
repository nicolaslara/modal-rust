# modal-rust-sdk

A third-party Rust client for Modal's control plane, used by the
[`modal-rust` facade](../modal-rust/README.md). It connects directly to the
`modal.client.ModalClient` gRPC service. Local client operations do not require
the `modal` Python CLI or the separate `modal-rs` crate.

This README describes the current source checkout. The crate is pre-release;
see [`Cargo.toml`](Cargo.toml) for its version and
[the roadmap](../../docs/ROADMAP.md) for open work.

## Role in the Rust execution path

This crate owns authentication, transport, codecs, and control-plane operations.
The facade adds typed function calls, macros, source packaging, and the
run/deploy workflow. Its `client` feature enables this SDK; authoring functions
and calling `.local()` do not require it.

The remote execution path still uses Python inside Modal. Functions are created
in FILE mode, with an importable Python module and callable rather than pickled
function bytecode. The facade's adapters forward JSON requests to a persistent
Rust `modal_runner --serve` process and return its JSON result envelopes.
Users do not need to write those adapters or install the Python CLI locally.

For `run`, the Rust build happens inside the function container, with cached
binaries/build artifacts available for reuse. For `deploy`, the binary is built
during image creation and the deployed adapter executes the prebuilt runner.
See the [run adapter](../modal-rust/src/remote/wrapper.py) and
[deploy adapter](../modal-rust/src/deploy/wrapper.py).

## Implemented surface

The table describes the typed operations in this crate. A vendored protocol
definition or generated method alone does not imply a supported high-level API.

| Area | Implemented | Boundary |
| --- | --- | --- |
| Connection | Token credentials from the environment or `~/.modal.toml`, explicit credentials, `ClientHello`, HTTPS, and worker Unix-socket connections inside containers | No OAuth integration or refresh-token manager |
| Apps | `AppGetOrCreate`, `AppCreate`, and `AppPublish`; ephemeral run apps and persistent deployments | No stop, list, logs, rollback, heartbeat, or tag API |
| Environments | Resolve the configured environment and its image-builder version through `EnvironmentGetOrCreate` | No environment administration API |
| Images | `ImageGetOrCreate` and `ImageJoinStreaming`; registry bases, Python provisioning, wrapper modules, build contexts, apt/pip installation, shell commands, and Rust toolchain installation | A subset of Modal's image-building API; no image lookup-by-ID or deletion wrapper |
| Function definitions | `FunctionPrecreate`, `FunctionCreate`, and `FunctionGet`; resource, timeout, retry-policy, schedule, autoscaler, checkpoint, webhook, and input-concurrency fields | Configuration support does not imply full runtime semantics; see the limits below |
| Invocation | Synchronous calls, spawn, ordered maps, spawn-map, result polling and `FunctionCallCancel` | Control-plane path. Cancellation requires server support. The facade streams independent calls |
| Mounts | Hosted client/Python mounts and local source uploads through `MountGetOrCreate` and `MountPutFile`; Cargo dependency-closure uploads and ignore rules | Large mount files use single-part blob upload |
| Volumes | Named resolution, function mounts, `VolumePutFiles2` uploads, `VolumeGetFile2` downloads and `VolumeDelete` by id | V2 file transfers only. No listing, commit/reload, rename or copy wrapper |
| Secrets | Named lookup with required keys and creation from an environment map through `SecretGetOrCreate` | No update, delete, or list wrapper |
| Dicts | Named lookup/create, get, batch update, put-if-absent, pop, contains, length, clear, delete and streaming `DictContents` | No ephemeral lifecycle |
| Queues | Named lookup/create, single or batch put/get, blocking polling, partition selection and expiry, length, clear and delete | No non-destructive iteration, ephemeral lifecycle or configurable wait when full |
| Blobs | `BlobCreate` and HTTP PUT for mount files and function inputs, `BlobGet` and HTTP GET for results | Buffered transfers and single-part uploads |
| Offline planning | Image and function request projections used by the facade's dry-run/dump tools | Request inspection does not execute or validate a deployment |

Implementation references: [client](src/client.rs),
[images](src/ops/image/render.rs), [function definitions](src/ops/function/spec.rs),
[invocation](src/ops/invoke.rs), [mount uploads](src/ops/local_dir.rs),
[Volumes](src/ops/volume.rs), [Secrets](src/ops/secret.rs),
[Dicts](src/ops/dict.rs), [Queues](src/ops/queue.rs), and
[planning](src/ops/planning.rs).

The facade exposes `#[cls]` through a Rust singleton and separate function
entrypoints for its methods. This does not implement native parameterized Modal
class binding. Its `#[endpoint]` and `#[web_server]` features use the function
webhook configuration on deployment. Schedules and static autoscaler settings
also travel through function creation; live autoscaler updates are not wrapped.

## Serialization

Function arguments use Concise Binary Object Representation (CBOR) to encode
`(args, kwargs)`. The low-level `invoke_cbor` API accepts these values directly.
The facade uses that transport to carry `(entrypoint, input_json)` and receives
a JSON envelope as a CBOR string.

The [input size check](src/ops/payload.rs) applies per encoded tuple, including
each map item. Function creation and lookup supply the general and asynchronous
limits. Missing limits default to 2 MiB and 8 KiB respectively. Spawned inputs
must meet both limits to stay inline. Only larger tuples use blob storage.
Client clones share the limits for each resolved function ID.

Raw function results retain their format and bytes. Typed CBOR decoding rejects
other formats; function results in Python's pickle format are not automatically
unpickled.

Dict and Queue operations carry opaque bytes at the SDK operation layer. The
facade uses the [restricted pickle codec](src/pickle.rs) for Python-compatible
plain data: strings, numbers, booleans, bytes, lists, dictionaries, and Rust
structs represented as dictionaries. Dict string keys use Python-compatible
protocol-4 bytes. Arbitrary pickled Python classes and functions are unsupported.

## Known invocation limits

The
[roadmap's invocation section](../../docs/ROADMAP.md#invocation-correctness)
links to the implementation and verification results.

1. **Function setup is serialized per `App`.** First callers of an entrypoint
   share its setup. The facade protects the cumulative set of published
   functions. Independent calls use cloned `ModalClient` handles on one channel
   and can overlap during invocation and polling.
2. **Handler failures use the exception channel.** When Modal delegates
   synchronous retries, the client resubmits the failed input under the
   policy. Each map entry has its own retry budget. The facade recovers
   tagged `Error::Handler` failures as structured Rust errors. Very large
   errors can lose details. See [limits](../../docs/reference.md#execution-model).
3. **Blob transfers are buffered.** Uploads require a single part. A large
   batch of individually inline arguments can still hit a request size limit.
   For [large inputs](../../docs/reference.md#function-payloads), budget memory
   for the encoded bytes as well as your data.
4. **Local deadlines stop waiting.** Use `cancel_function_call(id, false)` to
   request remote cancellation. Passing `true` may terminate other inputs
   in the same containers. A unary request keeps one key across transport
   retries. Deduplication depends on server support.
5. **Runner calls serialize within an adapter.** The run and deploy adapters
   hold a lock through each request and reply, including restart and fallback.
   See the [overlap check](../../docs/PARITY.md#concurrent-inputs).
6. **Schedules require zero arguments.** The [deployment adapter](../../docs/PARITY.md#scheduled-functions)
   binds one Rust entrypoint per timer. A one-off `run` creates no timer.

The [synchronous input retry loop](src/ops/input_retry.rs) handles failures
that Modal delegates to the client. A normal runner error envelope does not
enter this loop. Separately, a missing reply from the child can cause a
one-shot replay in the adapter.

The unary retry helper permits up to eight attempts with exponential backoff and
jitter. It retries errors classified as transient and returns other errors
immediately. This transport retry loop does not implement user-function retry
semantics. See [retry policy](src/retry.rs) and
[enqueue handling](src/ops/transport.rs).

The low-level map materializes all inputs and sends them in one enqueue
request. Partial acceptance returns an error. The facade's
[streaming map](../../docs/reference.md#streaming-maps) bounds the number
of independent calls and yields an indexed result per input.

## Remaining platform gaps

[Sandbox](src/ops/sandbox.rs) supports one initial command, lookup by ID,
polling, waiting, bounded log reads and termination. Interactive execution
and persistent Sandboxes remain open.

The typed surface does not yet cover native parameterized class
binding, network file systems, cloud-bucket mounts, proxies, tunnels, or clustered
functions. General function/app logs, metrics, statistics, call graphs, and live
autoscaler updates are also absent.

`ModalClient::inner_mut()` exposes the generated stub for operations outside the
typed surface. Callers using it own their request construction, retry behavior,
and compatibility with the server.

## Protocol provenance and verification

The client uses `tonic`/`prost`, `reqwest` with Rustls, Serde, CBOR, and the
restricted pickle codec. The vendored protocol comes from Modal's official
client repository; [`proto/SOURCE.toml`](proto/SOURCE.toml) records its revision
and update procedure. See [`NOTICE`](NOTICE) for attribution, including the
`modal-rs` transport and codec references.

Offline tests cover request construction, codecs, and operations against the
in-process mock backend. Live tests are opt-in. A passing mock test establishes
the tested client behavior, not full compatibility with production Modal.
