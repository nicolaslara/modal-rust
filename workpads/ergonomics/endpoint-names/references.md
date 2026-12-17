# Sources reviewed on 2026-12-17

- [Deploy planning and function specifications](../../../crates/modal-rust/src/control_plane.rs)
  validate entrypoint names and resolve the generated Python callables.
- [Deploy wrapper generation](../../../crates/modal-rust/src/deploy.rs)
  assigns attributes for endpoints, servers and scheduled functions.
- [Web factories](../../../crates/modal-rust/src/deploy/wrapper.py)
  dispatch requests and launch prebuilt servers.
- [Manifest tests](../../../examples/web-endpoint/tests/manifest.rs)
  check valid object tags and invalid names through the public interface.
