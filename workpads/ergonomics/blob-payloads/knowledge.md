# Function payload transport

Each client and its clones share a small map of per-function overrides.
A missing limit takes the default. An explicit zero uploads every nonempty
encoded tuple. Both limits apply to an asynchronous input. The comparison
is strict, so inputs at the threshold stay inline.

Uploads run before submission. Each accepted single-part plan pairs one
signed URL with one blob ID. If the server supplies several pairs, the
successful upload determines which ID goes in the input. The checksum
travels in the create request and the HTTP PUT. Successful blob results
use the same decoder and remaining wait budget as the caller's poll.

On 2026-12-15, the first five [public client tests](../../../crates/modal-rust-sdk/tests/mock_blob_payloads.rs)
failed against the original invocation code with only test infrastructure
added. Oversized inputs stayed inline and the client rejected blob results.
All five passed after changing transport. The tests use loopback gRPC and
HTTP. They do not measure throughput or prove production interoperability.

Laptop verification on 2026-12-15 passed the following checks.

- `cargo test --locked -p modal-rust-sdk -p modal-rust-testkit -p example-background-jobs`
  passed 217 tests including seven public payload tests. Additional checks
  cover fallback to the second upload URL and an invalid download URL.
- `cargo fmt --check`,
  `cargo clippy --locked -p modal-rust-sdk -p modal-rust-testkit -p example-background-jobs --all-targets -- -D warnings`,
  `cargo clippy --locked -p modal-rust -p modal-rust-macros -- -D warnings`,
  `bash -n scripts/check-examples.sh` and `git diff --check` passed.
- With `RUN_REMOTE` unset, `cargo run -p example-background-jobs --bin background_jobs -- --large`
  printed `local: job returned 3145728 label bytes`. Without `--large`
  the job completed 250,000 rounds with digest 17267777379177717202.
  The laptop checks excluded real Modal calls.

On 2026-12-15 on devbox-nicolas-5cb2, the 3 MiB example with
`RUN_REMOTE=1 cargo run --locked -p example-background-jobs --bin background_jobs -- --large`
uploaded its input. The worker's download failed connecting to
`localhost:11980`, the devbox's loopback object store. The full remote
round trip is unverified. The seven client tests use a loopback fixture
and cover both signed transfer directions.
A Python 1.6.4 echo function called with `echo.remote(b"X" * (3 * 1024 * 1024))`
also failed with ClientConnectorError on port 11980 on the same devbox.
