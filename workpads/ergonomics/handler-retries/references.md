# Sources reviewed on 2026-12-15

The [Rust client](../../../crates/modal-rust-sdk/src/auth.rs) identifies
itself to Modal as 1.6.4. The following references correspond to that
version of the locally installed Python package.

- [Worker exception output](https://github.com/modal-labs/modal-client/blob/py/v1.6.4/py/modal/_runtime/container_io_manager.py#L353-L400)
  copies `repr(exc)` to `GenericResult.exception` and trims long errors.
- [Object size limit](https://github.com/modal-labs/modal-client/blob/py/v1.6.4/py/modal/_utils/blob_utils.py#L37)
  sets the 2 MiB limit.
- [Mapped retry handling](https://github.com/modal-labs/modal-client/blob/py/v1.6.4/py/modal/parallel_map.py#L1425-L1494)
  tracks an attempt per input and updates retry tokens. The Rust client
  keeps user budget separate from the attempt number for lost inputs.
- [Synchronous unary calls](https://github.com/modal-labs/modal-client/blob/py/v1.6.4/py/modal/_functions.py#L295-L340)
  use the delegated policy. See the [existing Rust unary tests](../../../crates/modal-rust-sdk/tests/mock_input_retry.rs).
