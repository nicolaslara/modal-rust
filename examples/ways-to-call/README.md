# ways-to-call

One function (`square(n: i64)`), four invocation patterns side by side:
`.local()`, `.remote().await`, `.spawn()` + `.get()`, and `.map([...])`.
Teaches *how to actually call* a `#[modal_rust::function]` and when to reach
for each shape — all through the same typed `app.square(n)` method the macro
generates, no input/output type named at the call site.

## Run it

**Via the CLI** (single remote call, one result):

```bash
cd examples/ways-to-call
modal-rust run square --input '{"n":6}'
```

Expected output:

```json
{"ok":true,"value":36}
```

**Via the driver binary** (all four shapes; offline `.local()` runs by default,
live shapes require `RUN_REMOTE=1` and Modal credentials):

```bash
cargo run -p example-ways-to-call --bin ways_to_call
```

Expected output (offline only):

```
local:  square(6) -> 36
(skipping live .remote()/.spawn()/.map() — set RUN_REMOTE=1 with Modal credentials to run them)
```

To also run the three live shapes (`.remote()`, `.spawn()`, `.map()`):

```bash
RUN_REMOTE=1 cargo run -p example-ways-to-call --bin ways_to_call
```

## Concurrent calls

The [driver](src/bin/ways_to_call.rs) spawns `square(7)`, then polls its
result alongside a separate `square(6).remote()` call on the same `App`.
`tokio::try_join!` polls both futures. It returns results in argument order,
so the driver checks `49` for the spawned call and `36` for the other call.

The first calls to a given function share its setup. Once ready, independent
requests can be in flight together. Worker capacity determines whether their
execution overlaps. No per-container concurrency setting is required.

## Prereqs

Modal credentials configured (`modal token new`). Run `modal-rust doctor` to
check your toolchain and Modal auth before the first run.
