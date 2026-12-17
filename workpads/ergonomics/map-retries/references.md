# Sources reviewed on 2026-12-17

- [Output request and response fields](../../../crates/modal-rust-sdk/proto/api.proto#L2867-L2897)
  specify the attempt number, processing tokens, output cursor and cleanup flag.
- [Output polling](../../../crates/modal-rust-sdk/src/ops/transport.rs)
  advances the cursor after a complete response.
- [Map collection](../../../crates/modal-rust-sdk/src/ops/invoke.rs)
  and [per-input retry state](../../../crates/modal-rust-sdk/src/ops/map_retry.rs)
  share the map deadline.
- [Client regression tests](../../../crates/modal-rust-sdk/tests/mock_input_retry.rs)
  compare page layouts. The [retry example](../../../examples/retries/tests/invocation.rs)
  also checks handler attempts and payloads.
