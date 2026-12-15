# Retry Rust handler failures

Status: completed (offline checks and devbox run, 2026-12-15)

- Surface handler failures through Modal's retry machinery while preserving the original Rust error.
- Exercise recovery and exhaustion for unary and mapped calls with the same input.
- Keep the retry example and documentation in sync.

[Evidence](knowledge.md) and [sources](references.md).
