# Protect runner replies from handler output

Status: completed (2026-12-16)

- Keep protocol replies separate from handler and child-process diagnostics.
- Fail a malformed reply and retire that child before another caller can use it.
- Reproduce the three-call failure in both adapters and test recovery offline.
