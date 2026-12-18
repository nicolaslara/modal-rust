# Command and configuration reference

[First app](getting-started.md) · [Examples](../examples) · [Python compatibility](PARITY.md)

## Commands

Install [`modal-rust-cli`](../crates/modal-rust-cli) for the `modal-rust` binary.
Use [`modal-rust`](../crates/modal-rust) as the library dependency.
Run `modal-rust <command> --help` for flags and defaults.

| Command | Behavior |
| --- | --- |
| `doctor --rust [--project DIR]` | Check for credentials locally, locate Cargo and rustc, and check the release panic profile. Missing credentials fail the check. |
| `run NAME [--project DIR] --input JSON` | Resolve the named entrypoint, upload source and invoke an ephemeral Function. |
| `deploy NAME [--project DIR] --app APP` | Check that `NAME` exists, then publish **every entrypoint in the manifest** as a separate Function with a shared image. |
| `call NAME --app APP --input JSON` | Resolve the deployed Function and invoke the prebuilt runner. No project directory needed. |
| `volume put VOLUME LOCAL [REMOTE] [--force]` | Upload a file or directory. The CLI creates a missing Volume. The [Rust upload example](../examples/volumes#upload-from-the-host) requires an existing V2 Volume. Use `--force` to overwrite existing files. |

`--project` defaults to the current directory. Point it at the **crate** in a
workspace. `--app` defaults to `modal-rust-add-deploy`. Choose a distinct app
name to avoid updating someone else's deployment.

Supply `--input` inline or as `@path/to/input.json`. Omitting it sends
`{"a":40,"b":2}`, so pass `'{}'` explicitly for a zero-argument function.
A file only changes how the CLI reads the input.

## Function payloads

In this checkout the client measures each encoded argument tuple, including
the entrypoint and JSON string. It sends a blob ID when the tuple exceeds
the function's inline limit. Exactly at the limit the bytes stay inline.

| Call | Default inline limit per input |
| --- | --- |
| `run`, `call`, `.remote()`, `.map()`, `.starmap()`, `.for_each()` | 2 MiB |
| `.spawn()`, `.spawn_map()` | 8 KiB |

Function creation and lookup can override either limit. Asynchronous calls
must meet both limits. A low-level client using a function ID it has never
resolved uses the defaults. Uploads finish before submission, so `.spawn()`
can take time to return a handle.

The client downloads blob results before decoding them. Each payload must
fit in memory. Uploads must fit in a single part. For larger datasets or
repeated use, mount a Volume and pass the file path. Try the
[3 MiB job](../examples/background-jobs#large-payloads) to check a round trip.

## Function discovery

For `run` and `deploy`, the CLI normally builds a temporary runner and reads
its `--describe` manifest. It caches the manifest locally. If the crate has its
own [`modal_runner` binary](../examples/own-runner-bin), the CLI uses that
binary. With a local runner available, `run` can check input types before
uploading. `call` skips discovery entirely.

| Situation | Option |
| --- | --- |
| A dependency only builds on Linux | `--remote-describe` requests discovery on Modal. A cache miss uses billable compute. Local build failures never select this automatically. |
| Conditional compilation may change the entrypoints | `--verify-manifest` compares discovery results before proceeding. Both paths [share a cache key](../crates/modal-rust-cli/src/programmatic.rs). Agreement can come from the same cached manifest twice. It does not prove that a Linux build ran. |
| You already have a `modal-rust/describe@1` file | `--manifest FILE` uses the file and skips the local build. The selected name must be present. |
| You only need one simple entrypoint | `--no-local-build` alone constructs a single entry from the name and inline flags. **Decorator settings are lost**, including secrets, volumes and webhook settings. |

Choose one discovery mode. A supplied manifest or `--no-local-build` takes
precedence over verification and remote discovery. None of these options
skips compilation of the executable on Modal.

## Resources and images

The [macro](../crates/modal-rust-macros/src/args.rs) sets defaults.
[CLI overrides](../crates/modal-rust-cli/src/programmatic.rs) apply to the
selected entrypoint only. **CPU units differ between the two interfaces.**

| Resource | Rust attribute argument | Equivalent CLI override |
| --- | --- | --- |
| Two processor cores | `cpu = 2.0` | `--cpu 2000` in millicores |
| 4,096 mebibytes of memory | `memory = 4096` | `--memory 4096` |
| One graphics processing unit (GPU) | `gpu = "T4"` | `--gpu T4` |
| Ten minutes | `timeout = 600` | `--timeout 600` in seconds |

The default timeout is 1,800 seconds for `run` and 300 seconds for a deployed
Function. Compilation on `run` consumes the Function's memory and time.
For large builds, consider `deploy` to move compilation to the image build.

- [Autoscaling](../examples/autoscaling) controls `min_containers`,
  `max_containers`, `buffer_containers` and `scaledown_window`.
  Additional [concurrent inputs](PARITY.md#concurrent-inputs) wait for the same runner.
- [Image steps](../examples/pip-apt-image) support system packages, Python
  packages and shell commands. Use `image = Image(...)` for a function or
  `RemoteConfig` and `DeployConfig` for shared defaults. On deploy the **first
  image specification** in the deployment plan applies to all entrypoints.
  Split incompatible images into separate apps.
- [CUDA vector addition](../examples/cuda-vector-add) loads the GPU driver
  dynamically. [Burn](../examples/burn-add) needs a CUDA development image and
  the Rust toolchain. Requesting a GPU alone does not install a toolkit.

## Schedules

Use `#[function(schedule = Cron("0 9 * * 1"))]` for Mondays at 09:00 UTC
or `#[function(schedule = Period(hours = 1))]` for an hourly interval.
A cron expression accepts an optional second argument for the time zone.
The function must take no arguments. A scheduled method can take only
`&self`, including when the class sets the schedule. Web endpoints and web
servers cannot use schedules.

[Deploying the app](../examples/scheduled-job) activates **every schedule**
in the discovered manifest. Each timer sends an empty object to its Rust
function. Read changing inputs inside the function, for example from a
mounted Volume. Use `run` for a single invocation, or `call` with
`--input '{}'` to trigger the deployed job outside its normal schedule.

## Rust calls

[`App::local()`](../examples/quickstart/tests/local.rs) discovers registered
handlers in the linked crate. [`App::connect`](../examples/ways-to-call/src/bin/ways_to_call.rs)
adds the remote client. The CLI enables `client` for you. See
[dependency placement](getting-started.md#call-from-another-rust-module)
for your own binaries and tests.

| Task | Approach |
| --- | --- |
| Pass named arguments | The macro generates a typed method and an `Input` struct. Import the generated trait, such as `AddCall`. |
| Accept a [custom struct](../examples/custom-types) as the sole input | For a single bare custom type, pass the struct to `app.function(name)`. Its fields form the input object. There is no extra wrapper field or generated call trait. |
| [Overlap calls](../examples/ways-to-call#concurrent-calls) | Use `tokio::try_join!` on futures borrowing one connected `App`. A pending `get` can run alongside a new submission. First calls to one entrypoint share setup. |
| [Submit one job](../examples/background-jobs) | `.spawn().await?` returns a handle. `.get(None).await?` uses the configured default wait. A wait deadline interrupts a pending poll. Use `.cancel(false).await?` to request remote cancellation. Terminating containers with `true` may interrupt other inputs. |
| [Fan out](../examples/fan-out-map) | `.map(inputs)` collects an ordered vector. On a typed call, the input passed to the method that created the handle is discarded. Each item must supply the complete input. |
| [Run for side effects](../examples/spawn-map-foreach) | `.for_each(inputs)` waits and discards outputs. `.spawn_map(inputs)` returns after submission. |
| [Inspect a deployment](../examples/deploy-and-call) | `App::dry_run` and `dump_deploy_manifest` project requests offline. They cannot establish remote behavior. |

## Streaming maps

The [fan-out driver](../examples/fan-out-map#streaming-results) checks each
reading against its original document. Use `.map_stream(inputs, limit, order)?`
on a function or typed call. This requires the `client` feature in the current
checkout. The published 0.1.0-alpha.4 release has the batch method only.

Call `.next().await` to pull the next `(index, result)`. The index starts at
zero. Each `Result` belongs to one input. You can log an error and keep
polling. The stream returns `None` after all results have been yielded.

| Method or order | Submission and delivery |
| --- | --- |
| `.map(inputs).await` | One batch. Collects the full vector in input order. |
| `MapOrder::Input` | Independent calls. Later results wait for earlier inputs and count toward the bound. |
| `MapOrder::Completion` | Independent calls. Yields results as soon as the client receives them. |

The limit must be positive. The stream pulls from an iterator as slots open.
It makes one remote call per item, so it sends more requests than a batch.
Each call has its own deadline. Keep polling to drive work. Dropping the
stream stops further submission. Calls already accepted by Modal may finish.

## Storage and credentials

Use [named secrets](../examples/secrets) for credentials. `required_keys`
applies to every named secret on that entrypoint. Keep inline `env` values
non-sensitive. They appear in source and the manifest. The client creates a
named secret if missing, so changing a literal may leave an existing value in use.

For [Volumes](../examples/volumes), [Dicts](../examples/dict-kv) and
[Queues](../examples/queue-pipeline), `from_name` creates a missing object.
Use `lookup` to require an existing one. Host-side access requires the
`client` feature.

- **Volumes.** Mount a Volume with `"/mount/path=volume-name"` or upload
  with `Volume::put` or `volume put`. To download a V2 file on the host,
  `read_file` returns the bytes in memory and `read_file_into` writes to
  an asynchronous writer a block at a time. Discard partial output on error.
- **Dicts.** `update` writes a batch of string keys and serializable values
  in one request. `keys`, `values` and `items` stream just the fields requested.
  Call `next().await?` until it returns `None`. Order is unspecified.
- **Queues.** `partition("jobs")` returns a handle for an independent queue
  of items in first-in, first-out order. A key uses 1 to 64 UTF-8 bytes.
  Each put sets the expiry for the **whole partition**. The default is
  24 hours. `with_partition_ttl` accepts whole seconds from 1 to 86,400.
  `len` and `clear_partition` affect the selected partition. `total_len` counts
  all partitions. **An unscoped `clear` removes every partition's items.**
  On a named partition, `clear` only removes items from that partition.
  [Batch reads](../examples/queue-pipeline#reading-several-items-at-once) can
  return a full 64 MiB partition. `get_many` and `get_raw` remove items
  before the client decodes them. Request fewer items to limit memory use.

## Sandboxes

The [Sandbox example](../examples/sandbox-command) requires the `client`
feature. `Sandbox::create` takes an app name, an `ImageSpec`, an argument
vector and a positive lifetime in seconds. The client creates the app if
missing, resolves the image and sends the command directly. Shell syntax
requires an explicit shell. No Function or project source is submitted.
A successful creation returns an ID before the command has necessarily started.

Use `poll` to check once or `wait` with a local deadline. A nonzero process
exit is `SandboxExit::Exited(code)`. Service timeouts and termination have
distinct outcomes. Dropping the handle or reaching a local deadline leaves
the Sandbox running. Save `id()` to attach later using `Sandbox::from_id`.
Use `terminate` to request shutdown and `wait` to confirm it.

`stdout` and `stderr` read text from the beginning until end of stream.
Each takes a byte limit and a local timeout. Exceeding either returns an
error. Interactive execution and filesystem access are outside this API.

## Web and state

- [`#[cls]`](../examples/stateful-class) stores the result of `#[enter]` in
  the runner process. A restarted process can initialize again. Each
  `#[method]` has its own dotted name and inherits class settings unless
  overridden. Deployed classes can request a [memory snapshot](../examples/snapshot-class)
  of initialized state. Make initialization safe to repeat.
- [`#[endpoint]`](../examples/web-endpoint) accepts a request body containing
  the input object. On deploy it gets a **public** address by default.
  Set `requires_proxy_auth = true` for Modal proxy authentication. Send
  requests to that address after deployment. `call` expects a regular
  Function. The response is the value itself. Decode errors return 422 and
  handler failures return 500 with `kind` and `message`.
- [`#[web_server]`](../examples/burn-lm-bench) runs a server on the declared
  port. The server owns routing and streaming. The URL is available on deploy.

When deploying [web endpoints or servers](../examples/web-endpoint#entrypoint-names),
use a nonempty entrypoint name with ASCII letters, digits, dots, underscores
or hyphens. The client checks names before building the image. Punctuation
matters. For example, `api-v1`, `api.v1` and `api_v1` select different
handlers. Redeploy affected apps to regenerate the adapters.

## Execution model

The [Rust client](../crates/modal-rust-sdk) sends the entrypoint and serialized
input to an importable Python adapter on Modal. The [run adapter](../crates/modal-rust/src/remote/wrapper.py)
builds mounted source on a cache miss. The [deploy adapter](../crates/modal-rust/src/deploy/wrapper.py)
executes only the binary baked into the image. Both normally keep one
`modal_runner --serve` child alive and exchange one line per request and reply.
A broken pipe or end of stream can trigger a second execution in a fresh process.
Make writes idempotent. A malformed reply, including a blank line, fails the
call. The adapter discards the child and starts a fresh one on the next call.

The [runner](../crates/modal-rust-runtime/src/lib.rs) looks up a registered
function pointer and returns one JSON envelope per request. Use `eprintln!`
for diagnostics. Standard output belongs to the protocol.

On Unix, including Modal containers, this checkout's runner saves the reply
pipe before invoking handlers. It redirects standard output from handlers
and their subprocesses to standard error. Keep startup logs on standard
error in [custom runners](../examples/own-runner-bin), including output
before the runtime starts. Other platforms still require handlers to keep
standard output clean.

Rebuild the runner with the updated runtime and redeploy using the updated
CLI. An older runner can emit a log line that looks exactly like a valid
reply. The adapter alone cannot distinguish the two.

| Error kind | Meaning |
| --- | --- |
| `decode_error` | Malformed input or a type mismatch |
| `unknown_entrypoint` | No registered handler for this name |
| `function_error` | Handler returned `Err`. [Serializable errors](../examples/error-handling) can include `details`. |
| `encode_error` | Output serialization failed |
| `panic` | The runner caught an unwinding panic. `.local()` calls the handler directly and can unwind into your caller. |

For ordinary remote calls, both adapters report `function_error` to Modal
as a failed attempt. [Configured retries](../examples/retries) reuse the
same input. Other runner error kinds travel as response data. The final
handler error crosses Modal's exception channel, so keep messages and
details free of secrets. At 2 MiB or more including the adapter tag, the
adapter keeps the first 1,024 characters of the message, appends an omission
notice and clears the details and backtrace. The [adapter tests](../examples/retries/tests/handler_contract.rs)
check the tagged size in UTF-8 bytes for both `run` and `deploy`. An incomplete
exception payload surfaces as a client error.

The CLI exits with 0 for a successful envelope and 1 for a failed envelope.
Build, transport and credential failures may occur before any envelope exists.

## Run build cache

A fresh `run` container can reuse a compiled `modal_runner` from the
`modal-rust-cargo-cache` volume. The wrapper checks the Modal image ID,
Rust and Cargo versions and host triples, the build command (including the
package and profile), and compiler settings such as `RUSTFLAGS`,
`CARGO_BUILD_TARGET` and Cargo profile overrides. It also hashes each mounted
file's path and contents, including the generated runner, manifests, feature
defaults and `Cargo.lock`. A match skips `cargo build`. The function still
executes for every call.

Source edits can reuse a Cargo archive from the same build configuration.
Different configurations use separate archives and consume additional volume
space. An unavailable image ID, missing lockfile, failed version probe or
unreadable source bypasses both caches. A warm process keeps its built runner.

If a build script or `env!` reads other inputs, such as a mutable volume
or a custom environment variable, set `#[function(cache = false)]`. The
wrapper cannot infer every external input. See the
[timeout and cache example](../examples/timeout-and-cache).

## Environment variables

The [registry](../crates/modal-rust/src/env.rs) also lists internal and
test-only variables. Set these public options in the process running the CLI
or your Rust program.

| Variable | Effect |
| --- | --- |
| `MODAL_RUST_PACKAGE`, `MODAL_RUST_SOURCE_DIR` | Override library package and source discovery. The CLI infers both from `--project`. |
| `MODAL_RUST_BASE_IMAGE`, `MODAL_RUST_INSTALL_RUST` | Choose a base image. Set the second variable to `1` if it needs a Rust toolchain. |
| `MODAL_RUST_NO_CACHE` | `1` disables the run cache by default. An explicit `cache` attribute takes precedence. |
| `MODAL_RUST_CACHE_TARGET` | `0` omits Cargo's `target/` from the run cache archive. |
| `MODAL_RUST_DEP_PREBUILD` | `0` disables the separate dependency build layer during deployment. |
| `MODAL_RUST_DEPLOY_APP` | Overrides `DeployConfig::default()` in Rust. Use `--app` with the CLI. |
| `MODAL_RUST_SNAPSHOT_BEST_EFFORT` | `1` allows lazy initialization if snapshot preparation fails. The default fails container startup. |

The internal container setting `MODAL_RUST_SERVE=0` runs ordinary calls in
fresh processes. **It still executes user code.** Only the web-server launcher
treats this setting as a dry run.
