# Make run cache hits depend on the effective Rust build

Status: complete. [Offline evidence and limits](knowledge.md).

- Preserve the run and deploy build boundary.
- Scope persisted binaries to source, package, image, target, toolchain,
  build command and compilation environment. Treat unreadable inputs as misses.
- Check stable hits and changed inputs with the actual wrapper offline.
- Document behavior in the timeout and cache example and reference.
