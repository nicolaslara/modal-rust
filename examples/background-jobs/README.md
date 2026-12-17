# background-jobs

Fire-and-forget with `.spawn()`: enqueue a job and get a handle back
immediately, do other work, then collect the result later with
`.get(timeout)`. Teaches the async-job pattern — the difference from
`.remote()`, which blocks until the result is ready.

## Waiting for a result

The [driver](src/bin/background_jobs.rs) calls `get(None)`. The job sets
`timeout = 780`, so the caller waits up to 900 seconds, including the
120-second buffer. Use `get(Some(duration))` to choose a shorter or longer
wait. A local timeout leaves the job running.

## Run it

```bash
cd examples/background-jobs
modal-rust run run_job --input '{"label":"nightly","rounds":1000}'
```

Expected output (`digest` is deterministic for the given input):

```json
{"ok":true,"value":{"label":"nightly","rounds":1000,"digest":<u64>}}
```

To tour the `.spawn()` + `.get(timeout)` flow locally (no Modal credentials
needed for the offline path):

```bash
cargo run -p example-background-jobs --bin background_jobs
```

## Large payloads

Pass `--large` to send a 3 MiB label through the same handler. The local
run checks the full label and prints `local: job returned 3145728 label bytes`.

```bash
cargo run -p example-background-jobs --bin background_jobs -- --large
```

With Modal credentials, also spawn a job and compare its result with the
local one. This starts a remote CPU function and may incur charges.

```bash
RUN_REMOTE=1 cargo run -p example-background-jobs --bin background_jobs -- --large
```

Look for `get:   job returned 3145728 label bytes`. The client uploads
oversized inputs before returning the handle. It downloads blob results
during `get`. See the [size limits](../../docs/reference.md#function-payloads).

## Prereqs

Modal credentials configured (`modal token new`). Run `modal-rust doctor --rust`
to check your environment first.

## Request cancellation

On a configured test backend, submit one job and ask Modal to cancel it.

```bash
RUN_REMOTE=1 CANCEL_JOB=1 cargo run --locked -p example-background-jobs --bin background_jobs
```

The example prints `cancellation requested` after the server acknowledges
`handle.cancel(false)`. The job can finish before the request arrives.
Passing `true` may interrupt other inputs in the same containers. A timeout
on `get` or dropping the handle only ends the local wait. Retain the call
identifier for `ModalClient::cancel_function_call` if needed later.

This operation requires server support. A backend reporting a missing
input plane region rejected the request. The job may still be running.
