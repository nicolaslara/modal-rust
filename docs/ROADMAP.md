# modal-rust roadmap

For current support, see the [Python SDK comparison](PARITY.md).

## Open adapter issues

- **Handle timer calls.** The deployed adapter [requires two arguments](PARITY.md#scheduled-functions).
  Reject incompatible schedules at registration or supply a zero-argument
  adapter bound to one entrypoint. Test a timer invocation through the
  adapter and verify a scheduled call on Modal before claiming support.

## Open: invocation correctness (Go SDK comparison, 2026-10-21)

The original comparison used the Go SDK. The duplicate-execution and
deadline risks below come from inspecting the code. Their frequency on
Modal is unknown.

### 1. Concurrent calls through one `App`

Implemented in this checkout. [`App`](../crates/modal-rust/src/app.rs) clones
a client handle per invocation. [Regression tests](../crates/modal-rust/tests/app_concurrency.rs)
withhold results until a second request reaches the mock server. They cover
two concurrent first calls, a pending `get` alongside a new `spawn` and a
pending map alongside a deployed call. A separate test checks that successive
publications keep both functions when two entrypoints start together.

### 2. Propagate Rust handler failures into Modal failure handling

Both Python adapters return a nonempty `{"ok":false,...}` runner envelope as a
normal string. The facade converts it into a Rust error only after the Modal
call succeeds. The offline deployed-adapter check confirmed that a
`function_error` envelope returns without raising. Consequently, setting
`#[function(retries = N)]` alone does not let Modal recognize and retry these
handler failures. See the [run adapter](../crates/modal-rust/src/remote/wrapper.py),
[deploy adapter](../crates/modal-rust/src/deploy/wrapper.py), and
[`Function::remote`](../crates/modal-rust/src/function.rs).

Acceptance criteria:

- Define how handler failures reach Modal's failure handling while retaining
  structured Rust error details and the runner's envelope contract. Cover both
  run and deploy paths, including persistent and one-shot runners.
- Prove recovery through the invocation interface using a handler that fails
  initially and then succeeds with the same input. Verify exhaustion and attempt
  counts. Keep user-error retries distinct from transport and infrastructure
  retries.
- Extend the [retries example](../examples/retries/tests/manifest.rs) to
  demonstrate recovery with unchanged input. Cover both unary and mapped calls.

### 3. Support large function arguments and results

Invocation arguments are always sent inline, and blob-backed outputs are
explicitly rejected. Source and Volume upload support does not cover function
payloads. Go uploads arguments using size thresholds from function metadata and
downloads blob-backed results. See
[`ops/invoke.rs`](../crates/modal-rust-sdk/src/ops/invoke.rs).

Acceptance criteria:

- Select inline or blob transport using function metadata and appropriate
  synchronous/asynchronous defaults. Apply it to remote, spawn, and map calls.
- Download and decode blob-backed results through the same typed result path as
  inline results. Test payloads below, at, and above the threshold, plus upload
  and download failures, through the public invocation interface.

### 4. Make retries safe and cancellation and deadlines explicit

Transport retries lack the stable idempotency key Go retains across attempts.
A lost response after a successful enqueue can therefore create duplicate work.
There is no public remote-call cancellation operation. Retry and invocation
deadlines are checked between awaited operations; an in-flight request can
outlive the advertised limit. See
[`ops/transport.rs`](../crates/modal-rust-sdk/src/ops/transport.rs),
[`retry.rs`](../crates/modal-rust-sdk/src/retry.rs), and
[`ops/invoke.rs`](../crates/modal-rust-sdk/src/ops/invoke.rs).

Acceptance criteria:

- Generate one idempotency key per logical remote procedure call (RPC), preserve
  it across transport retries, and use distinct keys for independent calls.
  Test a server that accepts an enqueue and loses the response before retry.
- Expose explicit remote call cancellation, including the container-termination
  option. Document the difference between stopping a local wait and cancelling
  remote execution; dropping a future must not imply remote cancellation.
- Enforce the remaining deadline across requests, polling, and backoff. Test a
  stalled request and a timeout shorter than the usual 55-second output poll.
  Report wait expiry separately from function execution failure.

---

## Documentation and examples

The [quickstart](../examples/quickstart), [guide](getting-started.md) and
[reference](reference.md) cover local and remote calls. Keep the README
examples in sync with their source and run `SKIP_LIVE=1 bash scripts/check-examples.sh`
for the offline checks.

## Next steps (features)

See the [Python comparison](PARITY.md) for what works today.

- **Invocation.** Support blob-backed arguments and results, streaming maps
  and explicit error handling per input.
- **Resources.** Support separate requests and limits for `cpu` and `memory`.
  Add a way to import a local environment file as a secret.
- **Classes.** Add class parameters and a teardown hook. Split CPU snapshot
  preparation from GPU initialization after restore. Evaluate GPU snapshots
  and snapshots for ordinary functions.
- **Web.** Add a temporary development URL, custom domains and endpoint
  labels. Consider supporting `#[endpoint]` on a class method.
- **Storage.** Add Dict iteration and batch updates. Support Queue partitions,
  expiry and retry on full queues. Add ephemeral lifetimes for both and
  host-side downloads for Volumes.
- **Sandboxes.** Consider a typed client for isolated command execution.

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
