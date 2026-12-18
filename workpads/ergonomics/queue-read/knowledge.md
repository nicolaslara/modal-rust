# Large Queue reads

On 2026-12-17 the [regression test](../../../crates/modal-rust/tests/mock_dict_queue.rs)
against the unmodified client failed with `OutOfRange` on a 4,608,020-byte
response. Tonic's default decode limit is 4,194,304 bytes. The mock had
already removed five 900 KiB items. Retrying the read cannot recover them.

The [client](../../../crates/modal-rust-sdk/src/ops/queue.rs) sets a 65 MiB
decode limit on the cloned stub for each `QueueGet`. Each item in the
response adds a one-byte field tag and at most three length bytes to its
payload. At most 5,000 items add 20,000 bytes to the 64 MiB payload limit.
The extra MiB accommodates that overhead. Other operations retain their limits.

Both the default and named partition tests check every byte, order, empty
queue and one request per partition. A separate devbox probe against the
same mock also returned 64 one-MiB items in order in one request, with zero
items remaining. These checks cover response decoding. A network interruption
or a value codec error can still occur after removal.
