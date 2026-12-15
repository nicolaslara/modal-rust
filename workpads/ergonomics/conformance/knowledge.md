# Shared cases, 2026-12-15

[Version 1](../../../examples/python-parity/cases-v1.json) pairs each input
with its expected value or domain error. Independent implementations check
the fixture before comparing reports. A transport or startup error fails the
suite. The Rust failure must include structured details for the rejected ID.

Lists use sequential local calls in offline mode. The live test exercises
ordered `map` and the terminal result of a permanently failing function
configured with one retry. It cannot count retry attempts. Local state is
checked on one Python class instance and one Rust process singleton. The
live test excludes that case because a later call may use another worker.

Offline checks on `Nicolass-MacBook-Pro.local`

- `python examples/python-parity/python_sdk.py` returned the six expected
  records under both 1.7.0 and 1.6.4. The 1.7.0 run used the full cached
  wheel in an isolated import directory and the Python 3.13 environment
  from the installed 1.6.4 package. The 1.6.4 run used that environment
  directly. Both reports matched, including the integer `9223372030412324865`.
- `cargo fmt --check`, `bash -n scripts/check-examples.sh` and
  `git diff --check` passed.
- `cargo test -p example-python-parity` passed the local fixture test.
  The Python test is opt-in and was run separately with both clients.
- `cargo test --locked -p example-python-parity --test compare -- --exact python_local --ignored --nocapture`
  matched six cases under Python 1.7.0 and six under 1.6.4.
- In an isolated copy I changed the large-integer expected value by one.
  Python 1.7.0 rejected that case by name and showed both exact values.
- The separate [comparison workflow](../../../.github/workflows/python-parity.yml)
  runs the 1.7.0 local test without Modal credentials. Its YAML parsed
  locally. The hosted runner and its dependency installation were not tested.

- `cargo clippy --locked -p example-python-parity --features live --all-targets -- -D warnings`
  passed. The documented `local_fixtures` command passed and the live
  integration test compiled with `--no-run`.

Checks on `devbox-nicolas-5cb2`

Using `PYTHON=$HOME/.local/share/uv/tools/modal/bin/python`, Modal Python
1.6.4 and Rust matched six local cases and five remote cases.

- `cargo test -p example-python-parity --test compare -- --exact python_local --ignored --nocapture`
- `cargo test -p example-python-parity --features live --test compare -- --exact python_remote --ignored --nocapture`

The remote result covers two successful calls, one terminal domain error
and ordered and empty maps.

The Python 1.7.0 wheel was installed in a separate environment with
`uv pip install --python "$PYTHON" modal==1.7.0`. The development stack had
no published 1.7.0 client mount. With `MODAL_SYNC_ENTRYPOINT=1` on that
environment, the client uploaded its own package for the run.

Two runs of the shared test reached Rust's ordered map and returned
`Function call has expired`. A successful partial poll was clearing the
entire channel. The regression command
`cargo test --locked -p modal-rust-sdk --test mock_ops map_cbor_returns_outputs_in_input_order`
reported `premature clear` before the change. It requires two reads and a
single zero-wait acknowledgement. The client preserves indexed results
and bounds final acknowledgement by one second or the remaining deadline,
whichever is shorter. Abandoned maps are left to expire.

After the change, with Python 1.7.0,
`MODAL_SYNC_ENTRYPOINT=1 cargo test --locked -p example-python-parity --features live --test compare -- --exact python_remote --ignored --nocapture`
matched five cases. Repeating the test with 1.6.4 and its published client mount also matched all five. The local comparison matched six.

The combined branch passed `bash scripts/ci-gate.sh` (700 tests, 7 ignored)
and `SKIP_LIVE=1 bash scripts/check-examples.sh` (39 checks) on the devbox.
