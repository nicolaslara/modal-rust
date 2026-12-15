# Deploy a weekly report

[`weekly_report`](src/lib.rs) runs every Monday at 09:00 UTC. A timer
supplies no arguments, so the handler loads its own data. The example uses a
fixed sample of 12 events, seven from the API and five from the web.

Run the report locally and compare the one-off and deployment plans from
the repository root. Both tests run without credentials.

```bash
cargo test -p example-scheduled-job --test manifest
```

To activate the timer, [configure credentials](../../docs/getting-started.md#run-on-modal)
and use the CLI from this checkout. Choose a new app name to avoid replacing
an existing deployment. **Deployment enables recurring, billable calls.**
Stop the app in the Modal dashboard when you finish testing.

```bash
app="weekly-report-$(date +%s)"
cargo run -p modal-rust-cli -- deploy weekly_report --app "$app" --project examples/scheduled-job
```

Each tick writes `weekly_report processed 12 events from 2 sources` to the
function logs. To check the result immediately, make an explicit call from
the same shell.

```bash
cargo run -p modal-rust-cli -- call weekly_report --app "$app" --input '{}'
```

Expect `total` to be 12 and `busiest` to be `api`. An explicit call leaves
the weekly timer active. See [schedules](../../docs/reference.md#schedules)
for intervals and restrictions.
