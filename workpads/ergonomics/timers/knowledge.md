# Timer dispatch on 2026-12-15

Each deployed scheduled function has its own Python callable. A zero-argument
invocation sends its bound Rust entrypoint and `{}` through the same handler
as a manual call. The adapter rejects attempts to override that entrypoint.
Distinct object tags such as `sync-v1`, `sync_v1` and `sync.v1` need distinct
Python attributes. An ephemeral run leaves the schedule unset.

The macro rejects scheduled web handlers and any scheduled function or method
with user parameters. The deployed binary also tries decoding `{}` at image
build time so an old manifest cannot schedule a handler that requires fields.
Hand-written registries need `function_checked` for this additional validation.

## Development deployment

The development box used a temporary copy of the weekly report with
`Cron("* * * * *")` for faster feedback. The checked-in schedule remains
09:00 UTC on Mondays. The coordinating agent observed the following results.

- `modal-rust deploy weekly_report --app "$app" --project examples/scheduled-job`
  logged `cargo build --release -p example-scheduled-job --bin modal_runner`
  twice, in steps 2 and 3.
- Before any manual call, the function logged
  `weekly_report processed 12 events from 2 sources`.
- `modal-rust call weekly_report --app "$app" --input '{}'` returned total 12,
  with seven from `api`, five from `web` and `api` busiest. Timer and call
  standard error contained zero occurrences of `cargo build`.
- The temporary app was stopped. Period dispatch was exercised offline only.
