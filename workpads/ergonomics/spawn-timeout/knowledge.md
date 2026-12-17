# Offline verification on 2026-12-17

The app resolved the function's timeout when provisioning the wrapper but
discarded it on both spawn paths. With a 1,800 second app default, a
3,600 second function had a 1,920 second wait budget. The handle now stores
3,720 seconds. A 15 second override yields 135 seconds. An omitted setting
still yields 1,920 seconds. Each explicit wait uses the caller's duration.

The regression inspects both handles after real requests to a mock. It also
calls `get` with a zero duration and checks the deadline error. Advancing
the whole clock in a single jump would also expire the transport timer,
so this test checks the resolved budgets without waiting for wall time.

Checks on `devbox-nicolas-5cb2` without live Modal calls

- `cargo test --locked -p modal-rust --lib spawned_results` passed 1 test.
- `cargo test --locked -p modal-rust --test app_concurrency` passed 4 tests.
- `cargo test --locked -p example-background-jobs` passed 9 tests.
- `cargo run -q -p example-background-jobs --bin background_jobs` reported
  250,000 rounds and digest 17267777379177717202.
