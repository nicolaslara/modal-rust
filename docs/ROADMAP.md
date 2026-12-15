# modal-rust roadmap

For current support, see the [Python SDK comparison](PARITY.md).

## Invocation correctness

These changes address the four issues found in the Go client comparison.
[Cancellation](../examples/background-jobs#request-cancellation) needs a
server that supports it. The [live test](../workpads/ergonomics/cancellation/knowledge.md)
saw the same missing input plane region error in Rust and Python.

### 1. Concurrent calls through one `App`

Implemented in this checkout. [`App`](../crates/modal-rust/src/app.rs) clones
a client handle per invocation. [Regression tests](../crates/modal-rust/tests/app_concurrency.rs)
withhold results until a second request reaches the mock server. They cover
two concurrent first calls, a pending `get` alongside a new `spawn` and a
pending map alongside a deployed call. A separate test checks that successive
publications keep both functions when two entrypoints start together.

### 2. Propagate Rust handler failures into Modal failure handling (implemented)

The [run](../crates/modal-rust/src/remote/wrapper.py) and
[deploy](../crates/modal-rust/src/deploy/wrapper.py) adapters raise tagged
exceptions on `function_error` from persistent and one-shot runners.
The [retry example](../examples/retries/tests/invocation.rs) exercises
recovery and exhaustion on unchanged input through the mock control plane.
See [retry behavior and limits](PARITY.md#retries-and-side-effects).

### 3. Large function arguments and results

Implemented for single-part uploads in this checkout. The
[payload code](../crates/modal-rust-sdk/src/ops/payload.rs) checks the encoded
size of each argument tuple. [Public client tests](../crates/modal-rust-sdk/tests/mock_blob_payloads.rs)
use local HTTP and gRPC servers to verify both thresholds, mixed blob and
inline results, and transfer failures. The
[background job example](../examples/background-jobs#large-payloads) checks
a 3 MiB round trip. Multipart uploads and streaming transfers remain open.

### 4. Request cancellation and bound waits

The [client](../crates/modal-rust-sdk/src/ops/transport.rs) retains an
idempotency key across transient retries of each unary request. The
[tests](../crates/modal-rust-sdk/tests/call_control.rs) simulate a lost
response and a stalled request. An elapsed wait leaves the remote job
alone. [Explicit cancellation](../examples/background-jobs) can proceed
while the same client is polling.

---

## Documentation and examples

The [quickstart](../examples/quickstart), [guide](getting-started.md) and
[reference](reference.md) cover local and remote calls. Keep the README
examples in sync with their source and run `SKIP_LIVE=1 bash scripts/check-examples.sh`
for the offline checks.

## Next steps (features)

See the [Python comparison](PARITY.md) for what works today.

- **Invocation.** Support multipart uploads. The
  [streaming map](reference.md#streaming-maps) limits independent calls and
  yields an indexed result per input. Explore incremental submission under
  one map call while preserving the [ordering and backpressure tests](../crates/modal-rust/tests/map_stream.rs).
- **Resources.** Support separate requests and limits for `cpu` and `memory`.
  Add a way to import a local environment file as a secret.
- **Classes.** Add class parameters and a teardown hook. Split CPU snapshot
  preparation from GPU initialization after restore. Evaluate GPU snapshots
  and snapshots for ordinary functions.
- **Web.** Add a temporary development URL, custom domains and endpoint
  labels. Consider supporting `#[endpoint]` on a class method.
- **Storage.** Add ephemeral Dict and Queue lifetimes, non-destructive
  Queue iteration and configurable waits for full queues. Support Volume
  directory listing, file copy and rename. See [current storage operations](reference.md#storage-and-credentials).
- **Sandboxes.** Extend the [initial command](../examples/sandbox-command) with interactive execution, streaming input and filesystem access.

### Build path and architecture

- **Keep discovery caches separate.** Local and remote discovery share a
  [cache key](../crates/modal-rust-cli/src/programmatic.rs). Ensure
  `--verify-manifest` compares independently obtained results. The
  [discovery options](reference.md#function-discovery) cover Linux-only
  builds. The [original analysis](local-build-coupling.html) describes the
  failure modes.
- **Evaluate the [dedicated builder proposal](precompile-builder-review.html).**
  Compare warm builds, GPU time and image size. Moving compilation to another
  service would change the current [build contract](reference.md#execution-model).
  Check architecture compatibility and artifact identity before considering it.
- **Benchmark before changing dispatch.** Keep the persistent runner as the
  baseline. The [benchmark plan](../benchmarks/README.md) needs a runnable
  harness for cold builds, warm calls, deployment, maps and spawning.
  Compare an optional Python extension only if local dispatch accounts for
  appreciable end-to-end latency.

## Maintenance

- Keep the mock server's protocol definitions synchronized with the
  [vendored protocol](../crates/modal-rust-sdk/proto/SOURCE.toml).
- Keep provisioning behavior consistent across run and deploy as shared
  configuration moves into smaller modules. Test the build boundary
  separately on each path.
- Keep mock connection helpers behind the `testkit` feature.
