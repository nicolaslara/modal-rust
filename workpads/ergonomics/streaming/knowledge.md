# Bounded map results

A stream polls independent calls through a connected App. Each input uses the
same encoding, deadline and error handling as `.remote()`. This depends on the
concurrent App change, which releases the provisioning lock before polling.
The existing batch `.map()` and runner protocol stay unchanged.

The limit includes ready results waiting for their turn in input order.
Completion order can admit new work as soon as the caller consumes any
result. Each failure retains its input index. Dropping the stream stops
submission and polling. It cannot revoke accepted work.

Each input incurs a separate call. The Python client uses one map call.
The comparison covers ordering and error delivery, without measuring remote
throughput. The optional `futures-util` dependency is active only with
`client`. The light facade keeps erroring stubs.

## Verification on 2026-12-15

- On the devbox the live `fan_out_map` driver with `RUN_REMOTE=1` and
  `--stream` returned word counts of 8, 12 and 6 for the three inputs.
  The driver checked each reading against its input and printed
  `streamed 3 documents`.
- On the laptop, `cargo test --locked -p modal-rust --test map_stream --test mock_remote --test mock_table`
  passed 34 checks and `cargo test --locked -p example-fan-out-map` passed
  eight. Ten additional runs of the built `map_stream` test binary passed
  all 40 executions. The mock holds the first result until explicitly released.
  In completion order, the second result can report an error and a third
  call can finish while the first is still pending.
- `cargo tree --locked -p modal-rust --no-default-features -e normal` did
  not list `futures-util`, `tonic`, `reqwest` or `modal-rust-sdk`.
  `cargo fmt --check`, `bash -n scripts/check-examples.sh` and
  `git diff --check` passed.
- `env -u RUN_REMOTE cargo run --locked -p example-fan-out-map --bin fan_out_map`
  printed 8, 12 and 6 words on the laptop. A separate default-feature
  consumer under `target/` ran both light entrypoints with `cargo run --offline`
  and asserted both returned `Error::NotImplemented`.
- `cargo clippy --locked -p modal-rust -p example-fan-out-map --all-targets -- -D warnings`
  passed.
- `cargo clippy --locked -p modal-rust -p modal-rust-macros -- -D warnings`
  passed on the light facade.
