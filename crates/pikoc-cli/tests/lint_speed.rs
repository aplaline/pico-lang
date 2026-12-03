//! `pikoc lint` stays fast (#143): linting the standard library has a CPU-time budget, and two
//! runs report the same thing (files are linted in parallel; the report is in file order).
//!
//! Linting used to lower every file's program to MIR: 9.4 s on the standard library with a
//! release build. Now it stops after type checking. The budget is on CPU time, not wall-clock
//! time: that doesn't depend on how many cores the runner has (parallel linting would hide a
//! return to lowering on a big machine) or on what else is running. That lint skips MIR is
//! also checked directly, in pikoc-lint's `signature_errors_without_lowering`.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// The CPU time `pikoc lint stdlib` may use per file, user and system, all threads. With this
/// test's debug build on linux-arm64 it used 14–18 s at first and 33 s by 2026-11-29 (67 files,
/// each checked with the core library: about 0.35 s apiece, so it grows with the library), and
/// 86 s plus the same growth when lint lowered to MIR (about 1.3 s more per file). linux-x64 CI
/// runners used about 0.8 s per file by 2026-12-03 (60 s for 76 files, past a fixed 60 s
/// budget), so the budget is per file: room for a loaded machine, and under what lowering would
/// cost. macOS runners are about twice as slow, so their budget is twice as big.
const PER_FILE: Duration = Duration::from_millis(if cfg!(target_os = "macos") {
    2400
} else {
    1200
});

/// The `.pi` files under `dir`, recursively.
fn pi_files(dir: &Path) -> u32 {
    std::fs::read_dir(dir)
        .expect("read stdlib")
        .flatten()
        .map(|e| {
            let p = e.path();
            if p.is_dir() {
                pi_files(&p)
            } else {
                u32::from(p.extension().is_some_and(|x| x == "pi"))
            }
        })
        .sum()
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The CPU time this process's waited-for children have used so far.
fn children_cpu() -> Duration {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `u` is a valid `rusage` to fill in.
    let rc = unsafe { libc::getrusage(libc::RUSAGE_CHILDREN, &mut u) };
    assert_eq!(rc, 0, "getrusage failed");
    let t = |tv: libc::timeval| {
        Duration::from_secs(tv.tv_sec as u64) + Duration::from_micros(tv.tv_usec as u64)
    };
    t(u.ru_utime) + t(u.ru_stime)
}

/// `pikoc lint stdlib`'s report, and the CPU time it used.
fn lint_stdlib() -> (String, Duration) {
    let before = children_cpu();
    let out = Command::new(env!("CARGO_BIN_EXE_pikoc"))
        .current_dir(repo())
        .args(["lint", "stdlib"])
        .output()
        .expect("run pikoc lint");
    let cpu = children_cpu() - before;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (text, cpu)
}

#[test]
fn linting_the_stdlib_is_fast_and_deterministic() {
    let (first, cpu) = lint_stdlib();
    let files = pi_files(&repo().join("stdlib"));
    let budget = PER_FILE * files;
    eprintln!("pikoc lint stdlib: {cpu:?} of CPU time for {files} files");
    assert!(first.contains(" file(s)"), "no summary line:\n{first}");
    assert!(
        cpu < budget,
        "`pikoc lint stdlib` used {cpu:?} of CPU time, over its budget of {budget:?} for {files} files (#143)"
    );
    let (second, _) = lint_stdlib();
    assert_eq!(first, second, "two runs of `pikoc lint stdlib` differ");
}
