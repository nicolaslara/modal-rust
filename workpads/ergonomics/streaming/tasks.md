# Streaming maps

Status: completed (2026-12-15)

- Preserve the existing batch map and the default light build.
- Accept an iterator lazily and limit the number of active unary calls.
- Yield indexed results in input or completion order and continue after an error.
- Test both modes on a mock server. Update the fan-out driver and documentation.
