# Retry timing across map pages, 2026-12-17

With two failures on separate pages, waiting for the first retry delayed
reading the second page. Two one-second backoffs could then exceed a
1.6-second map deadline. Each input now records its own retry time.
While any input runs, the client polls until the next retry is due.
When all unfinished inputs are waiting, the client sleeps until then.

A read interrupted by a retry leaves its cursor unchanged. Map polls
request no cleanup until the final acknowledgement. A stale output
cannot spend a second retry for the same attempt. Each retry still
gets its own request so its replacement token is unambiguous.

Offline checks on `devbox-nicolas-5cb2` with the mock control plane

- On `36118e9` plus the new test, `cargo test --locked -p modal-rust-sdk --test mock_input_retry simultaneous_failures_share_a_wait_even_on_separate_pages`
  failed after 1.01 seconds with `GENERIC_STATUS_FAILURE`.
- `cargo test --locked -p modal-rust-sdk --test mock_input_retry` passed
  8 tests. Both page layouts returned `[0, 1]` with two retry requests.
  An idle poll resumed at the same cursor. A 500 ms deadline rejected
  a one-second backoff without a retry request.
- `cargo test --locked -p modal-rust-sdk --test mock_ops --test call_control --test mock_blob_payloads`
  passed 15 tests.
- `cargo test --locked -p example-retries` passed 5 invocation tests and
  1 manifest test. The healthy input arrived on a separate page.
- `cargo clippy --locked -p modal-rust-sdk -p example-retries --all-targets -- -D warnings`
  passed.

`cargo fmt --check` and `git diff --check` passed on `Nicolass-MacBook-Pro.local`.

The mock controls pagination and the stalled response. No live Modal
calls were needed to exercise these cases.
