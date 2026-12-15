# Verification on 2026-12-15

Forcing a second caller between the first write and read swapped A and B on
[f88a7c7](https://github.com/nicolaslara/modal-rust/commit/f88a7c7).
With the per-adapter lock, `cargo test --locked -p own-runner-bin --test overlap`
passed on the laptop and devbox. Each adapter ran three pairs against the
real runner, covering warm reuse, a killed child with one-shot recovery,
and restart. A single child runs one exchange at a time. This test makes
no throughput claim.
