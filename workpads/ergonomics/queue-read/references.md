# Queue read sources

Checked 2026-12-17.

- [Modal Queue limits](https://modal.com/docs/sdk/py/latest/Queue) specify
  1 MiB per item, 5,000 items and 64 MiB total per partition.
- [QueueGetResponse](../../../crates/modal-rust-testkit/proto/api.proto#L4138)
  stores repeated byte strings in field 2.
- [Mock QueueGet](../../../crates/modal-rust-testkit/src/servicer.rs#L794)
  removes items before returning the response.
- [Tonic 0.14.9 decode limit](https://docs.rs/tonic/0.14.9/tonic/client/struct.Grpc.html#method.max_decoding_message_size)
  controls the maximum decoded response size per client.
