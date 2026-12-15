# Sources checked on 2026-12-15

- [Modal Python 1.7.0](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_functions.py#L720-L722) requires a scheduled function callable without arguments. Also checked the adjacent Modal client source at `client/py/modal/_functions.py`.
- [Deployment plan and tests](../../../crates/modal-rust/src/control_plane.rs), [timer adapter](../../../crates/modal-rust/src/deploy/schedule.py), [runner input validation](../../../crates/modal-rust-runtime/src/lib.rs) and [weekly report](../../../examples/scheduled-job).
