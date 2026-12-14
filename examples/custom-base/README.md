# Choose a base image

Use a custom image when the default Rust image lacks system dependencies.
If the base lacks Rust, set `install_rust = true` to add the toolchain
[pinned by the client](../../crates/modal-rust-sdk/src/ops/mod.rs).

## Inspect the build without credentials

From the repository root, run the [driver](src/bin/custom_base.rs).

```bash
cargo run -p example-custom-base --bin custom_base
```

The driver calls `App::dry_run`. Look for `FROM nvidia/cuda:12.6.3-devel-ubuntu22.04`
and the rustup command with `--default-toolchain 1.100.0`. This checks the
planned image commands without building the image or requesting hardware.

## Run on Modal

The same options are available through environment variables. This example
uses a Python base, installs Rust and invokes the [checksum function](src/lib.rs).
[Configure credentials](../../docs/getting-started.md#run-on-modal) first.
This command uses billable compute.

```bash
MODAL_RUST_BASE_IMAGE=python:3.12-slim MODAL_RUST_INSTALL_RUST=1 \
  modal-rust run probe --project examples/custom-base --input '{"value":42}'
```

The result contains the input value and its 64-bit checksum. The checksum
is independent of the base image. Check the build logs to verify the image.
