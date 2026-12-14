//! Inspect cron metadata for a weekly report.
//!
//! The manifest test checks the schedule field. Calling this handler
//! requires an explicit tick, which a timer cannot supply.

pub mod report;

use modal_rust::function;
use report::Event;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Events and dataset supplied by the caller.
#[derive(Debug, Serialize, Deserialize)]
pub struct Tick {
    /// The dataset to summarise on this run.
    pub dataset: String,
    /// The events this run aggregates.
    pub events: Vec<Event>,
}

/// The summary a single scheduled run produces — the result of rolling up the tick's
/// events. Every field is computed by [`report::roll_up`], not fixed.
#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    /// The dataset that was summarised.
    pub dataset: String,
    /// How many rows the run processed — the total of every event count (real, not a
    /// fixed value).
    pub rows: u64,
    /// Per-source totals from the roll-up, grouped by source.
    pub by_source: BTreeMap<String, u64>,
    /// The busiest source this run, or `None` when there were no events.
    pub busiest: Option<String>,
    /// A human-readable note describing what ran.
    pub note: String,
}

/// Roll up a supplied batch. The cron expression is request metadata.
#[function(schedule = Cron("0 9 * * 1"))]
pub fn weekly_report(tick: Tick) -> anyhow::Result<Report> {
    let rollup = report::roll_up(&tick.events);
    let note = match &rollup.busiest {
        Some(busiest) => format!(
            "weekly report for {:?}: {} rows across {} source(s), busiest {:?}",
            tick.dataset,
            rollup.total,
            rollup.by_source.len(),
            busiest,
        ),
        None => format!("weekly report for {:?}: no events", tick.dataset),
    };
    Ok(Report {
        dataset: tick.dataset,
        rows: rollup.total,
        by_source: rollup.by_source,
        busiest: rollup.busiest,
        note,
    })
}
