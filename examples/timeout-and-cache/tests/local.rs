//! Offline proof (zero Modal, zero network) that `spin` runs a REAL deterministic
//! computation — the operational knobs (`timeout`, `cache`) are metadata, but the body
//! genuinely folds `0..iterations` into a checksum. `.local()` round-trips the user
//! structs through the macro-inferred wire I/O without any Modal in the loop.
//!
//! Check the documented checksum and the behavior of empty and longer folds.

use example_timeout_and_cache::{Done, Job};
use modal_rust::App;

#[test]
fn spin_matches_the_readme_via_local() {
    let app = App::local();
    let done: Done = app
        .function("spin")
        .local(Job {
            iterations: 100_000,
        })
        .unwrap();

    assert_eq!(done.iterations, 100_000);
    assert_eq!(done.checksum, 17_291_338_106_501_482_928);
    let readme = include_str!("../README.md");
    assert!(readme.contains(&format!(
        r#""iterations":{},"checksum":{}"#,
        done.iterations, done.checksum
    )));
}

#[test]
fn empty_fold_is_zero() {
    let done = example_timeout_and_cache::spin(Job { iterations: 0 }).unwrap();
    assert_eq!(done.iterations, 0);
    assert_eq!(done.checksum, 0);
}

#[test]
fn fold_is_deterministic() {
    // Same input -> same output: a pure CPU function, safe to retry/cache.
    let a = example_timeout_and_cache::spin(Job { iterations: 5_000 }).unwrap();
    let b = example_timeout_and_cache::spin(Job { iterations: 5_000 }).unwrap();
    assert_eq!(a.checksum, b.checksum);
}

#[test]
fn longer_runs_change_the_checksum() {
    // The loop actually runs every iteration: more work -> a different accumulator.
    let short = example_timeout_and_cache::spin(Job { iterations: 100 }).unwrap();
    let long = example_timeout_and_cache::spin(Job { iterations: 101 }).unwrap();
    assert_ne!(short.checksum, long.checksum);
}
