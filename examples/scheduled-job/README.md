# Inspect a cron schedule

`weekly_report` groups events by source. Its `schedule = Cron("0 9 * * 1")`
setting describes Mondays at 09:00 UTC. The [manifest test](tests/manifest.rs)
checks the schedule in the planned request. A separate local test supplies
three events and checks the total of 12 rows.

From the repository root, run both tests without Modal credentials.

```bash
cargo test -p example-scheduled-job --test manifest
```

**Do not rely on this example for unattended execution.**
[Scheduled Functions](../../docs/PARITY.md#scheduled-functions) must accept
a call with no arguments. The Python adapter requires an entrypoint and input,
and this Rust handler needs a `Tick` containing `dataset` and `events`.
The timer supplies none of these. For a periodic workload, use an external
scheduler to call an ordinary deployed function with explicit input.
