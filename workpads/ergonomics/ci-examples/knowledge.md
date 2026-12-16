# Default features and example checks

The CLI and facade tests enable the client in a default-member build.
Running `cargo test --locked -p light-consumer --test light` in a separate
invocation selects the default facade through the quickstart. The dependency
check also catches an unconditional transport dependency if the stubs still
return the right errors.

On 2026-12-16 on devbox-nicolas-5cb2 with Rust 1.100.0,
`bash scripts/ci-gate.sh` passed formatting, lint, 700 default-member tests
(7 ignored), 2 isolated consumer tests, 39 offline example checks and
whitespace checks. A separate copy with a stale quickstart command failed
`SKIP_LIVE=1 bash scripts/check-examples.sh`. Enabling `client` on the
quickstart in that copy failed both the dependency check and the disabled
client test. No calls to Modal were needed.

The local build on the devbox used 7 GiB for incremental state across
feature combinations. The hosted job disables incremental builds and
debug symbols to limit disk usage.
