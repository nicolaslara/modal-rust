# Offline verification on 2026-12-17

A failed block upload included the request URL in the formatted HTTP
client error. The regression with a synthetic signature on loopback showed
the marker in seven retry lines and the final error on the base client.
Strip the URL before formatting either a request or a response read failure.
The retry decision still uses the original error category.

The test captures the real diagnostics from a child test process. It verifies
that retry and final diagnostics still exist and that neither the synthetic
path nor the query marker appears. No real signed URL is used.

Checks on `devbox-nicolas-5cb2` without live Modal calls

- `cargo test --locked -p modal-rust-sdk --lib ops::volume` passed 13 tests.
- `cargo test --locked -p example-volumes` passed 9 tests.
- `cargo run --locked -q -p example-volumes --example upload -- --help` printed
  `upload <volume> <local-file> <remote-path>`.
