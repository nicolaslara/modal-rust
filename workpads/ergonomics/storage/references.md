# Sources checked on 2026-12-15

- Adjacent Modal Python client source under `client/py/modal` in the Modal repository.
  [Dict](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/dict.py)
  uses one batch update and requests key or value projections on a server stream.
  [Queue](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/queue.py)
  uses UTF-8 partition names of at most 64 bytes and a 24-hour default expiry.
  [Volume](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/volume.py)
  reads V2 blocks in order and pads omitted trailing zeroes.
  [Volume commands](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/cli/volume.py)
  accept an explicit version for a new Volume.
- [Vendored protocol](../../../crates/modal-rust-testkit/proto/api.proto)
  provides `DictContents`, Queue partition fields, `VolumeGetFile2` and `VolumeDelete`.
- [Dict and Queue integration tests](../../../crates/modal-rust/tests/mock_dict_queue.rs),
  [Volume integration tests](../../../crates/modal-rust/tests/mock_volume.rs),
  [development probes](../../../crates/modal-rust/tests/live_storage.rs).
