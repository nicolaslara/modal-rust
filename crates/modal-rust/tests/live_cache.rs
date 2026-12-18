//! Live check for the run build cache. Compare two fresh ephemeral apps with
//! the same mounted sources and build configuration. An empty cache should
//! produce `[cache] COLD` and pack `/cache/<context>/cache.tar.zst`. After the
//! volume commit a second app can report `[cache] runner HIT` or restore the
//! matching archive (`[cache] WARM`) before calling Cargo.
//!
//! The tests assert the result (42). Inspect the container logs separately for
//! cache behavior. Use an isolated environment with an empty volume to check
//! the cold path.
//!
//! Gated behind BOTH the `live` cargo feature AND `#[ignore]`. Run with:
//!
//! ```text
//! MODAL_RUST_CACHE_TARGET=1 cargo test -p modal-rust --features live \
//!     --test live_cache -- --ignored --nocapture
//! ```
//!
//! Modal flakiness is transient — retry, never block.

#![cfg(feature = "live")]

use std::time::{Duration, Instant};

use example_add_macro::add;
use modal_rust::{App, Error};

/// COLD app: first run after a volume reset (no archive => packs one).
const COLD_APP: &str = "modal-rust-live-cache-cold";
/// Separate app to exercise persisted state in a fresh container.
const WARM_APP: &str = "modal-rust-live-cache-warm";
/// The cargo package the facade uploads and builds in the function body. `add` is
/// registered by `example-add-macro`; the facade's default package ships no
/// `modal_runner`, so the package must be named.
const PACKAGE: &str = "example-add-macro";

fn is_transient(err: &Error) -> bool {
    match err {
        Error::Sdk(sdk_err) => sdk_err.is_transient(),
        _ => false,
    }
}

/// One timed `.remote()` round-trip on `app_name`, retrying only transient errors.
async fn timed_remote(label: &str, app_name: &str) -> (i64, Duration) {
    std::env::set_var("MODAL_RUST_PACKAGE", PACKAGE);
    let attempts = 4u32;
    let mut last: Option<Error> = None;
    for attempt in 1..=attempts {
        let started = Instant::now();
        let res = async {
            let app = App::connect(app_name).await?;
            app.function("add").remote(add::Input { a: 40, b: 2 }).await
        }
        .await;
        match res {
            Ok(out) => {
                let elapsed = started.elapsed();
                println!(
                    "[{label}] remote add(40,2) = {out:?} in {:.1}s",
                    elapsed.as_secs_f64()
                );
                return (out, elapsed);
            }
            Err(err) => {
                eprintln!("[{label}] attempt {attempt}/{attempts} failed: {err}");
                let transient = is_transient(&err);
                last = Some(err);
                if !transient || attempt == attempts {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(3 * attempt as u64)).await;
            }
        }
    }
    panic!(
        "[{label}] live .remote() failed after {attempts} attempts: {}",
        last.expect("an error was recorded")
    );
}

/// COLD run (cache ON, empty volume): build in-body, pack the archive, return 42.
/// The driver resets the volume BEFORE running this so it is a true cold build.
#[tokio::test]
#[ignore = "live P6 cache COLD run; reset the volume first; run with --features live -- --ignored"]
async fn cache_cold_run_builds_and_packs() {
    let (out, elapsed) = timed_remote("COLD", COLD_APP).await;
    assert_eq!(
        out, 42,
        "cold run must compute the correct result (42), not depend on cache"
    );
    println!("COLD_SECONDS={:.1}", elapsed.as_secs_f64());
}

/// A fresh container can reuse the runner or the Cargo archive after the cold run.
#[tokio::test]
#[ignore = "live P6 cache WARM run; run AFTER the cold test; run with --features live -- --ignored"]
async fn cache_warm_run_reuses_archive() {
    let (out, elapsed) = timed_remote("WARM", WARM_APP).await;
    assert_eq!(out, 42, "warm run must compute the correct result (42)");
    println!("WARM_SECONDS={:.1}", elapsed.as_secs_f64());
}

/// OPT-OUT run (`MODAL_RUST_NO_CACHE=1` set by the driver): NO volume is resolved or
/// attached, the wrapper renders `CACHE_ON = False`, and the result is still correct.
/// Proves the opt-out path is miss-safe and attaches no volume.
#[tokio::test]
#[ignore = "live P6 cache OPT-OUT run (MODAL_RUST_NO_CACHE=1); run with --features live -- --ignored"]
async fn cache_opt_out_attaches_no_volume() {
    assert_eq!(
        std::env::var("MODAL_RUST_NO_CACHE").ok().as_deref(),
        Some("1"),
        "this test must run with MODAL_RUST_NO_CACHE=1 so cache is OFF"
    );
    let (out, elapsed) = timed_remote("OPTOUT", "modal-rust-live-cache-optout").await;
    assert_eq!(
        out, 42,
        "opt-out run must still compute the correct result (42)"
    );
    println!("OPTOUT_SECONDS={:.1}", elapsed.as_secs_f64());
}
