# Large string keys in Dict

On 2026-12-17 the [interop test](../../../crates/modal-rust/tests/mock_dict_queue.rs)
against the unmodified client found a 65,535-byte Python key but returned
`None` for the same lookup at 65,536 bytes, where `Some(7)` was expected.
CPython starts omitting the protocol 4 frame at 65,536 bytes of UTF-8 data.
The threshold excludes the opcode and length. Modal compares encoded keys.

On the devbox with CPython 3.12.3 and Modal Python 1.7.0 the two encoders
agreed on all five inputs. Run this in the Python SDK environment.

```bash
python - <<'PY'
import pickle
from modal._serialization import serialize
for key in ["a"*65535, "a"*65536, "é"*32767, "é"*32768, "é"*32769]:
    data = serialize(key)
    assert data == pickle.dumps(key, protocol=4)
    print(len(key.encode("utf-8")), len(data), data[:3].hex())
PY
```

| Character | UTF-8 bytes | Pickle bytes | Prefix (hex) |
| --- | ---: | ---: | --- |
| a | 65,535 | 65,553 | 800495 |
| a | 65,536 | 65,545 | 800458 |
| é | 65,534 | 65,552 | 800495 |
| é | 65,536 | 65,545 | 800458 |
| é | 65,538 | 65,547 | 800458 |

Use one key encoding for all typed operations. Checking two keys would
break atomic insert-if-absent semantics and could expose an older value
after a pop. The [migration example](../../../examples/dict-kv#upgrading-large-keys)
copies the original bytes with a conditional insert and leaves conflict
resolution to the owner. Existing shorter keys and all values keep their
encoding.
