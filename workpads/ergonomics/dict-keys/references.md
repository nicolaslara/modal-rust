# Dict key sources

Checked 2026-12-17.

- [CPython 3.12 string framing](https://github.com/python/cpython/blob/3.12/Modules/_pickle.c#L2204-L2211)
  and [3.14 string framing](https://github.com/python/cpython/blob/3.14/Modules/_pickle.c#L2298-L2305)
  compare the data size to the 64 KiB target.
- [Modal Python 1.7.0 Dict](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/dict.py)
  serializes keys with the [Modal serializer](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_serialization.py).
- [Rust key encoder](../../../crates/modal-rust-sdk/src/pickle.rs) and
  [typed and raw Dict operations](../../../crates/modal-rust/src/dict.rs).
