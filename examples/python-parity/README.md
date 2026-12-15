# Compare Rust and Python function results

[One versioned file](cases-v1.json) supplies inputs and expected results
to [Rust](src/lib.rs) and [Python](python_sdk.py). The
[comparison test](tests/compare.rs) checks each implementation against the
file, then compares their outputs by case name.

Run the commands below from the repository root. Start with the Rust
fixtures. They need no credentials or Python installation.

```bash
cargo test -p example-python-parity --test compare -- --exact local_fixtures
```

For the side-by-side local test, use Python 3.11 to 3.15 with Modal 1.7.0.
The test also accepts 1.6.4 for environments using the Rust client's
[reported version](../../crates/modal-rust-sdk/src/auth.rs).

```bash
python3 -m venv target/parity-python
target/parity-python/bin/python -m pip install modal==1.7.0
PYTHON="$PWD/target/parity-python/bin/python" cargo test -p example-python-parity --test compare -- --exact python_local --ignored --nocapture
```

Expect `Python SDK 1.7.0 and Rust matched 6 cases`. Both local checks
stay on your machine after installation.

| Case | What the comparison checks |
| --- | --- |
| Unicode | The item ID survives a round trip, including an emoji. |
| Large integer | The product of two 32-bit integers stays exact above the range where floating point can represent every integer. |
| Permanent failure | A Python `ValueError` and Rust `RunnerError::Function` carry the same domain message. Rust separately verifies the structured item ID. |
| Ordered map and empty map | The returned list preserves input order, repeated IDs and empty input. Local tests call each item in sequence. |
| Local class reuse | Repeated increments produce `[4, 2, 0]` on one instance. Rust uses a process singleton. Python uses one explicit instance. |

## Optional live comparison

Configure [Modal credentials](../../docs/getting-started.md#run-on-modal)
for both clients in the same environment. This starts two ephemeral apps
and consumes compute. It exercises `remote` and ordered `map` directly.
The counter case is local only because calls can land on different workers.

```bash
PYTHON="$PWD/target/parity-python/bin/python" cargo test -p example-python-parity --features live --test compare -- --exact python_remote --ignored --nocapture
```

Expect five matching cases. Both quote functions request one retry. A
permanent failure compares the final message only. See the [retry
example](../retries) for attempt-count tests. Passing these cases does
not establish full [Python SDK parity](../../docs/PARITY.md).

## Add a case

Add a unique name, an operation, an input and the expected result to
`cases-v1.json`. For a new operation, add matching branches to both
evaluators. Bump the file version for incompatible format changes.
