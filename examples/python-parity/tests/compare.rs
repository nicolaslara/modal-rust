//! One shared input file and two independent implementations. The default
//! checks require neither an installed Python SDK nor Modal credentials.

use std::collections::BTreeMap;
use std::process::Command;

use example_python_parity::{CounterCls, Item, Total};
use modal_rust::{App, Error, RunnerError};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Suite {
    version: u32,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    op: String,
    input: Value,
    expected: Value,
}

type Results = BTreeMap<String, Value>;

async fn evaluate(app: &App, case: &Case, remote: bool) -> Value {
    match case.op.as_str() {
        "quote" => {
            let item: Item = serde_json::from_value(case.input.clone()).unwrap();
            let id = item.id.clone();
            let call = app.function("quote");
            let result = if remote {
                call.remote::<_, Total>(item).await
            } else {
                call.local::<_, Total>(item)
            };
            match result {
                Ok(total) => json!(total),
                Err(Error::Runner(RunnerError::Function { message, details })) => {
                    // Rust keeps structured details alongside the shared domain message.
                    assert_eq!(details, Some(json!({ "id": id })));
                    json!({ "error": message })
                }
                Err(other) => panic!("{}: unexpected failure {other}", case.name),
            }
        }
        "map" => {
            let items: Vec<Item> = serde_json::from_value(case.input.clone()).unwrap();
            let totals = if remote {
                app.function("quote")
                    .map::<_, Total, _>(items)
                    .await
                    .unwrap_or_else(|e| panic!("{}: map failed: {e}", case.name))
            } else {
                items
                    .into_iter()
                    .map(|item| app.function("quote").local::<_, Total>(item).unwrap())
                    .collect()
            };
            json!(totals)
        }
        "counter" if !remote => {
            let inputs: Vec<i64> = serde_json::from_value(case.input.clone()).unwrap();
            let totals: Vec<_> = inputs
                .into_iter()
                .map(|n| app.counter().add(n).local().unwrap())
                .collect();
            json!(totals)
        }
        op => panic!("unsupported operation {op}"),
    }
}

async fn rust_results(remote: bool) -> Results {
    let suite: Suite = serde_json::from_str(include_str!("../cases-v1.json")).unwrap();
    assert_eq!(suite.version, 1);
    let app = if remote {
        App::connect("rust-parity-rust").await.unwrap()
    } else {
        App::local()
    };
    let mut results = Results::new();
    for case in suite.cases {
        if remote && case.op == "counter" {
            continue;
        }
        let actual = evaluate(&app, &case, remote).await;
        assert_eq!(actual, case.expected, "Rust case {}", case.name);
        assert!(
            results.insert(case.name, actual).is_none(),
            "duplicate case"
        );
    }
    assert!(!results.is_empty());
    results
}

#[derive(Deserialize)]
struct Report {
    sdk: String,
    results: Results,
}

async fn compare(remote: bool) {
    let mut cmd = Command::new(std::env::var("PYTHON").unwrap_or_else(|_| "python3".into()));
    cmd.arg(concat!(env!("CARGO_MANIFEST_DIR"), "/python_sdk.py"));
    if remote {
        cmd.arg("--remote");
    }
    let output = cmd.output().expect("launch the Python SDK test");
    assert!(
        output.status.success(),
        "Python SDK test failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let report: Report =
        serde_json::from_str(stdout.lines().last().expect("Python SDK report")).unwrap();
    let rust = rust_results(remote).await;
    assert_eq!(rust, report.results, "Python SDK {}", report.sdk);
    println!(
        "Python SDK {} and Rust matched {} cases",
        report.sdk,
        rust.len()
    );
}

#[tokio::test]
async fn local_fixtures() {
    rust_results(false).await;
}

#[tokio::test]
#[ignore = "requires a Python environment with modal 1.7.0 or 1.6.4"]
async fn python_local() {
    compare(false).await;
}

#[cfg(feature = "live")]
#[tokio::test]
#[ignore = "runs both SDKs on Modal"]
async fn python_remote() {
    compare(true).await;
}
