//! A deployed timer invokes `weekly_report` with no arguments.
//!
//! A timer cannot supply function arguments.
//! ```compile_fail
//! #[modal_rust::function(schedule = Period(minutes = 5))]
//! pub fn report(id: i32) -> anyhow::Result<i32> { Ok(id) }
//! ```

pub mod report;

use modal_rust::function;

/// Summarize the bundled sample. A production job can read current data
/// from a mounted Volume here, without requiring the timer to pass a path.
#[function(schedule = Cron("0 9 * * 1"))]
pub fn weekly_report() -> anyhow::Result<report::Rollup> {
    let events = [("api", 3), ("web", 5), ("api", 4)].map(|(source, count)| report::Event {
        source: source.to_owned(),
        count,
    });
    let summary = report::roll_up(&events);
    eprintln!(
        "weekly_report processed {} events from {} sources",
        summary.total,
        summary.by_source.len()
    );
    Ok(summary)
}
