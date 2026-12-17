# Web handler names, 2026-12-17

On `36118e9` plus the new regression, invoking `api-v1` through its
function specification returned `api_v1`. Both assignments wrote to
`web_api_v1` in the same Python module. An endpoint named `server_x`
and a server named `x` could also overwrite one another.

The deploy wrapper and function specifications share one encoding.
An underscore becomes `_u`, a hyphen becomes `_h` and a dot becomes `_d`.
The prefixes `web_`, `server_` and `scheduled_` separate the three kinds of
callable. The Modal object tag and the runner dispatch argument keep the
original spelling. Deploy planning checks names before generating code.
Redeploy affected apps to bake the new assignments into the image.

Offline checks on `devbox-nicolas-5cb2`

- `cargo test --locked -p modal-rust --lib deploy_web_adapters` reproduced the
  wrong dispatch on the base commit.
- `cargo test --locked -p modal-rust --lib` passed 138 tests. The new
  regression executed the baked Python with a stub framework and runner.
  Each of four endpoints returned its own name. Each of four servers
  received its own entrypoint and port.
- `python3 crates/modal-rust/src/deploy/wrapper_test.py` passed 12 tests.
  Python reported two subprocess resource warnings both on this change
  and with the wrapper and tests from `36118e9`.
- `cargo test --locked -p web-endpoint` passed 13 tests. This includes
  both README checks and rejection of six invalid names for each of the
  two web handler kinds.
- The example commands `cargo test -p web-endpoint --test local` and
  `cargo test -p web-endpoint --test manifest` passed 3 and 4 tests.
- `cargo clippy --locked -p modal-rust -p web-endpoint --all-targets -- -D warnings`
  passed.

`cargo fmt --check` and `git diff --check HEAD` passed on `Nicolass-MacBook-Pro.local`.

No endpoint was published. The test substitutes a recorder for the
launcher and makes no live Modal calls.
