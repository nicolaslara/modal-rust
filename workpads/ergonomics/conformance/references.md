# Sources reviewed on 2026-12-15

- [Modal Python 1.7.0](https://pypi.org/project/modal/1.7.0/), the release
  used in the [SDK comparison](../../../docs/PARITY.md). The offline test
  used a cached wheel with SHA-256 digest
  `bdabc75f7946dbf0666f5f466cdda1c86878747856e4b807ac91abd44f1bd859`.
- [Python local dispatch](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_functions.py#L2148)
  and [class initialization](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/cls.py).
- [Python ordered map](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/parallel_map.py#L1062-L1109)
  and the [Rust map interface](../../../crates/modal-rust/src/function.rs).
- [Modal Python 1.6.4](https://pypi.org/project/modal/1.6.4/) is the
  additional compatibility version. The [Rust client](../../../crates/modal-rust-sdk/src/auth.rs)
  identifies itself as this version.
- [Partial map reads and final acknowledgement](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/parallel_map.py#L435-L504)
  and [indexed get](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_functions.py#L269-L285).
- [Rust request construction](../../../crates/modal-rust-sdk/src/ops/invoke.rs)
  and [two-page test](../../../crates/modal-rust-sdk/tests/mock_ops.rs).
