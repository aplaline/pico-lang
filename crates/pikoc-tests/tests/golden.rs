//! Runs every fixture in `tests/run` and `tests/fail`.
//! Set `PIKOC_TEST_FILTER=substring` to run a subset.
//! `PIKOC_TEST_RUN_TIMEOUT=seconds` (300 by default): a program still running after it is killed and
//! its fixture fails.

use std::path::Path;

#[test]
fn golden() {
    if std::env::var_os("PIKOC_TEST_EXPORT").is_some() {
        return; // (see `export`)
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let filter = std::env::var("PIKOC_TEST_FILTER").ok();
    let report = pikoc_tests::run_all(&root, filter.as_deref());
    let total = report.passed.len() + report.pending.len() + report.failed.len();
    assert!(total > 0, "no fixtures found under {}", root.display());
    if report.failed.is_empty() {
        println!("{}", report.render());
    } else {
        panic!("\n{}", report.render());
    }
}

/// `PIKOC_TEST_EXPORT=<dir>` with `PIKOC_TEST_TARGET=<target>`: builds the run fixtures for the
/// target into the directory for `pikoc-golden-run` (CI runs them on Windows) instead of running
/// anything.
#[test]
fn export() {
    let Some(out) = std::env::var_os("PIKOC_TEST_EXPORT") else {
        return;
    };
    let target =
        std::env::var("PIKOC_TEST_TARGET").expect("PIKOC_TEST_EXPORT needs PIKOC_TEST_TARGET");
    let target = pikoc_driver::Target::parse(&target).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests");
    let filter = std::env::var("PIKOC_TEST_FILTER").ok();
    let (n, failed) = pikoc_tests::export_all(&root, filter.as_deref(), target, Path::new(&out));
    for (name, e) in &failed {
        eprintln!("──── BUILD FAILED {name}\n{e}\n");
    }
    println!("exported {n} fixtures for {target}");
    assert!(
        failed.is_empty(),
        "{} fixtures failed to build",
        failed.len()
    );
}
