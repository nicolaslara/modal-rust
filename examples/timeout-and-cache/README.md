# Timeout and build cache

[`spin`](src/lib.rs) uses `#[function(timeout = 1800, cache = true)]`.
Each call has 30 minutes to compute a checksum. The cache stores build
artifacts. A repeated call computes the checksum again.

## Check the result offline

From the repository root, run the local dispatch and function manifest tests.

```bash
cargo test -p example-timeout-and-cache
```

## Run on Modal

Configure Modal credentials and install the CLI first.

```bash
cd examples/timeout-and-cache
modal-rust run spin --input '{"iterations":100000}'
```

Expected output

```json
{"ok":true,"value":{"iterations":100000,"checksum":17291338106501482928}}
```

Repeat the command in the same directory. A fresh container can report
`[cache] runner HIT` if the source, lockfile, image, toolchain and compiler
settings match. An edit to [the fold](src/compute.rs) requires a build,
which can reuse compiled dependencies. A missing lockfile bypasses the
persistent cache. See [run build cache](../../docs/reference.md#run-build-cache)
for the full list of inputs and when to set `cache = false`.
