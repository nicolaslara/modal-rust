# Sources checked on 2026-12-15

- [Python 1.7.0 map options](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/parallel_map.py#L1066-L1084)
  and its [single map call](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/parallel_map.py#L348-L357).
  Checked against the local 1.7.0 package.
- [Ordered buffering](https://docs.rs/futures-util/0.3.34/src/futures_util/stream/stream/buffered.rs.html)
  and [unordered buffering](https://docs.rs/futures-util/0.3.34/src/futures_util/stream/stream/buffer_unordered.rs.html).
  Checked the installed source for `futures-util` 0.3.34, the version pinned
  by [Cargo.lock](../../../Cargo.lock).
- [Facade methods](../../../crates/modal-rust/src/function.rs) and
  [mock tests](../../../crates/modal-rust/tests/map_stream.rs).
