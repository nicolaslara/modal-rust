//! Analyze a batch locally. With `RUN_REMOTE=1`, compare those results
//! with one remote `.map()` batch or a bounded `.map_stream()` using
//! `--stream`. Each document is independent and can finish in any order.

use example_fan_out_map::{Document, Reading};
use modal_rust::{App, MapOrder};

/// The batch to fan out over — three independent documents. Order matters only in
/// that the result comes back aligned to it.
fn corpus() -> Vec<Document> {
    [
        ("intro", "modal rust maps one function over many inputs"),
        (
            "scale",
            "each input runs in its own container so the batch is parallel",
        ),
        ("recap", "results come back in input order"),
    ]
    .into_iter()
    .map(|(title, body)| Document {
        title: title.to_string(),
        body: body.to_string(),
    })
    .collect()
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let docs = corpus();

    // ----- OFFLINE: the local fan-out — map the real handler in-process ------------
    //
    // `App::local()` builds an in-process app from the `#[modal_rust::function]`
    // inventory. Running `app.function("analyze").local(doc)?` for each input, in
    // order, is the local mirror of `.map(..)`: same handler, same per-record result,
    // results in input order — but zero Modal, zero network, nothing to install.
    let app = App::local();
    let local: Vec<Reading> = docs
        .iter()
        .map(|doc| app.function("analyze").local(doc.clone()))
        .collect::<Result<_, _>>()?;

    println!(
        "local fan-out over {} docs (results in input order):",
        local.len()
    );
    for r in &local {
        println!("  {} -> {} words, {} min", r.title, r.words, r.minutes);
    }
    assert_eq!(
        local.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["intro", "scale", "recap"],
        "the local fan-out must return results in input order",
    );

    if std::env::var("RUN_REMOTE").as_deref() == Ok("1") {
        let app = App::connect("modal-rust-fan-out-map").await?;
        if std::env::args().skip(1).any(|arg| arg == "--stream") {
            run_live_stream(&app, docs, &local).await?;
        } else {
            run_live_map(&app, docs, &local).await?;
        }
    } else {
        println!("Set RUN_REMOTE=1 with Modal credentials to run the remote comparison.");
    }

    Ok(())
}

/// The live fan-out against a connected App. `App::connect("name").await` builds a
/// live control-plane client (reading `~/.modal.toml` / `MODAL_TOKEN_*`) and uses
/// the inventory registry, so the SAME `app.function("analyze")` handle drives the
/// `.map(..)` shape. We assert the remote results equal the local ones — identical
/// values, identical input order.
async fn run_live_map(
    app: &App,
    docs: Vec<Document>,
    expected: &[Reading],
) -> Result<(), Box<dyn std::error::Error>> {
    // `.map(docs)` enqueues all N inputs under one map call and returns `Vec<Reading>`
    // in input order. Each item is the function's wire input — here, your own
    // `Document` struct.
    let remote: Vec<Reading> = app.function("analyze").map(docs).await?;

    println!(
        "remote .map([..]) over {} docs (results in input order):",
        remote.len()
    );
    for r in &remote {
        println!("  {} -> {} words, {} min", r.title, r.words, r.minutes);
    }
    assert_eq!(
        remote, expected,
        "remote .map results must match the local fan-out"
    );

    Ok(())
}

/// Handle results as they arrive. Input indices let us check each result
/// without accumulating a second vector of readings.
async fn run_live_stream(
    app: &App,
    docs: Vec<Document>,
    expected: &[Reading],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut results =
        app.function("analyze")
            .map_stream::<_, Reading, _>(docs, 2, MapOrder::Completion)?;
    let mut successes = 0;
    while let Some((index, result)) = results.next().await {
        match result {
            Ok(reading) => {
                assert_eq!(reading, expected[index]);
                println!("input {index} -> {} words", reading.words);
                successes += 1;
            }
            Err(err) => eprintln!("input {index} failed: {err}"),
        }
    }
    if successes != expected.len() {
        return Err("some documents failed".into());
    }
    println!("streamed {successes} documents");
    Ok(())
}
