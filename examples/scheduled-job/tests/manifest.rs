use example_scheduled_job::WeeklyReportCall;
use modal_rust::{App, DeployConfig, Manifest, PlannedRequest, RemoteConfig};

fn scheduled_request(manifest: &Manifest) -> Option<&str> {
    let requests: Vec<_> = manifest
        .requests
        .iter()
        .filter_map(|r| match r {
            PlannedRequest::FunctionCreate { schedule, .. } => Some(schedule.as_deref()),
            _ => None,
        })
        .collect();
    assert_eq!(requests.len(), 1);
    requests[0]
}

#[test]
fn schedule_is_only_published_on_deploy() {
    let app = App::local();
    let deploy = app
        .dump_deploy_manifest(&DeployConfig {
            package: "example-scheduled-job".to_string(),
            use_cargo_scoping: false,
            ..DeployConfig::for_app("modal-rust-weekly-report")
        })
        .unwrap();
    assert_eq!(scheduled_request(&deploy), Some("cron(0 9 * * 1 @ UTC)"));

    let run = app
        .dry_run(
            "weekly_report",
            &RemoteConfig {
                package: "example-scheduled-job".to_string(),
                use_cargo_scoping: false,
                ..RemoteConfig::default()
            },
        )
        .unwrap();
    assert_eq!(scheduled_request(&run), None);
}

#[test]
fn empty_input_runs_the_report() {
    let summary = App::local().weekly_report().local().unwrap();
    assert_eq!(summary.total, 12);
    assert_eq!(summary.by_source["api"], 7);
    assert_eq!(summary.by_source["web"], 5);
    assert_eq!(summary.busiest.as_deref(), Some("api"));
}
