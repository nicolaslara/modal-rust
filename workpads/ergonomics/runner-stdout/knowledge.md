# Runner output isolation

On 2026-12-16 on macOS, a compiled handler that printed `processing A`
on the first call reproduced the failure on 558d0e1 in both adapters.
Calls A, B and C received the log line, A and B. Reply C remained unread.
After rebuilding the same handler, both adapters returned A, B and C in
order. Neither pipe contained another reply after closing the input.

The Unix runner keeps a private copy of the output pipe and redirects
descriptor 1 to standard error once, before dispatch. The copy closes on
exec. This also covers output from subprocesses and avoids redirecting
between calls. A log line can be a valid envelope, so parsing alone cannot
guarantee reply ownership. Existing apps need a rebuilt runner and a new
deployment. Custom startup code must keep standard output clean.

The Python adapters validate a complete line under the existing lock.
Malformed or interrupted reads retire the child without an adapter replay.
The broken pipe and end-of-stream fallback remains. Validation adds a JSON
parse to successful serve calls. Its performance impact was not measured.

## Verification on 2026-12-16

- `cargo test --locked -p own-runner-bin --test stdout --test overlap`
  passed on macOS and devbox-nicolas-5cb2. The three Python tests cover
  both adapters, eight bad or interrupted reads per adapter, and one-shot
  output. The new tests failed against the original code.
- The scheduled-call fixture supplied a reply without a line ending. After
  matching the runner's newline framing, the scheduled adapter test passed.
- On devbox-nicolas-5cb2, `bash scripts/ci-gate.sh` passed formatting,
  lint, 700 Rust tests (7 ignored) and whitespace checks.
  `SKIP_LIVE=1 bash scripts/check-examples.sh` passed 39 checks.
  These were offline process tests. No live apps were deployed.
