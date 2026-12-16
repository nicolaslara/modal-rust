# Test README commands and the default feature set

Status: completed (2026-12-16)

- Run the offline example harness in GitHub Actions and the local gate.
- Use the quickstart in a separate Cargo invocation to test local dispatch and
  disabled client methods. Reject transport dependencies in the default build.
- Check that stale commands and accidental client activation fail the gate.
