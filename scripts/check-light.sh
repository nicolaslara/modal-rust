#!/usr/bin/env bash
# Selecting the CLI or the facade's own tests also selects the client.
# Keep this consumer in its own Cargo invocation.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt -p light-consumer --check
deps=$(cargo tree --locked -p light-consumer --prefix none --color never)
if grep -E '^(modal-rust-sdk|tonic|hyper|prost|reqwest) ' <<<"$deps"; then
  echo "The default quickstart build pulled in client dependencies." >&2
  exit 1
fi
cargo clippy --locked -p light-consumer --all-targets -- -D warnings
cargo test --locked -p light-consumer --test light
