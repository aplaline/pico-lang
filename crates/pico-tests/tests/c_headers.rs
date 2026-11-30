//! pico and C programs together. `c:` imports of real C libraries (spec §12.2, decision 262):
//! `tests/c/zlib/main.pi` is built natively (with its `project.json`) and run, where zlib's
//! header and `libz.so` are installed (Linux). Libraries for C (spec §12.4, decision 263):
//! `tests/c/export/hash.pi` is built with `--lib static` and `--lib shared` and called by
//! `main.c` (Linux with clang). Outputs must be `expected.out`.

use std::path::Path;

#[test]
fn zlib() {
    let installed = cfg!(target_os = "linux")
        && Path::new("/usr/include/zlib.h").is_file()
        && [
            "/usr/lib/aarch64-linux-gnu/libz.so",
            "/usr/lib/x86_64-linux-gnu/libz.so",
        ]
        .iter()
        .any(|p| Path::new(p).exists());
    if !installed || !pico_driver::LLD_AVAILABLE {
        eprintln!("note: zlib isn't installed: skipping the c:zlib.h test");
        return;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/c/zlib");
    let checked = pico_driver::check_file(&dir.join("main.pi")).unwrap();
    assert!(!checked.has_errors(), "{}", checked.render_diagnostics());
    let exe = std::env::temp_dir().join(format!("pico-c-zlib-{}", std::process::id()));
    pico_driver::build_native(&checked, &exe, pico_driver::BuildOptions::default()).unwrap();
    let out = pico_driver::spawn::output(&mut std::process::Command::new(&exe)).unwrap();
    let _ = std::fs::remove_file(&exe);
    let want = std::fs::read_to_string(dir.join("expected.out")).unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), want);
}

/// `clang` (on `PATH` after `scripts/env.sh`), if it runs.
fn clang() -> Option<&'static str> {
    std::process::Command::new("clang")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|_| "clang")
}

#[test]
fn library_for_c() {
    let Some(cc) = clang().filter(|_| cfg!(target_os = "linux") && pico_driver::LLD_AVAILABLE)
    else {
        eprintln!("note: needs Linux, lld and clang: skipping the --lib test");
        return;
    };
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/c/export");
    let checked = pico_driver::check_file(&dir.join("hash.pi")).unwrap();
    assert!(!checked.has_errors(), "{}", checked.render_diagnostics());
    let out = std::env::temp_dir().join(format!("pico-c-export-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let want = std::fs::read_to_string(dir.join("expected.out")).unwrap();
    for (kind, lib) in [
        (pico_driver::LibKind::Static, "libhash.a"),
        (pico_driver::LibKind::Shared, "libhash.so"),
    ] {
        let opts = pico_driver::BuildOptions::default();
        pico_driver::build_library(&checked, &out.join(lib), opts, kind).unwrap();
        let exe = out.join("main");
        let mut c = std::process::Command::new(cc);
        c.arg(dir.join("main.c"))
            .arg("-I")
            .arg(&out)
            .arg("-o")
            .arg(&exe);
        match kind {
            pico_driver::LibKind::Static => c.arg(out.join(lib)).args(["-lm", "-lpthread"]),
            pico_driver::LibKind::Shared => c
                .arg(format!("-L{}", out.display()))
                .arg("-lhash")
                .arg(format!("-Wl,-rpath,{}", out.display()))
                .arg("-lpthread"),
        };
        let built = c.output().unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let run = pico_driver::spawn::output(&mut std::process::Command::new(&exe)).unwrap();
        assert_eq!(String::from_utf8_lossy(&run.stdout), want, "{lib}");
    }
    let _ = std::fs::remove_dir_all(&out);
}

/// `--lib` for every native target (#76): a static archive and a shared library (`.so`,
/// `.dylib`, `.dll` with its import library) in the target's format, naming the exports. Only
/// linux-gnu's run (above): the others are checked by their bytes.
#[test]
fn libraries_for_every_target() {
    if !pico_driver::LLD_AVAILABLE {
        eprintln!("note: needs lld: skipping");
        return;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/c/export");
    let out = std::env::temp_dir().join(format!("pico-c-libs-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    for (name, shared, magic) in [
        ("linux-x64", "libhash.so", &b"\x7fELF"[..]),
        ("linux-arm64-musl", "libhash.so", &b"\x7fELF"[..]),
        (
            "macos-arm64",
            "libhash.dylib",
            &[0xcf, 0xfa, 0xed, 0xfe][..],
        ),
        ("macos-x64", "libhash.dylib", &[0xcf, 0xfa, 0xed, 0xfe][..]),
        ("windows-x64", "hash.dll", &b"MZ"[..]),
        ("windows-arm64", "hash.dll", &b"MZ"[..]),
    ] {
        let target = pico_driver::Target::parse(name).unwrap();
        let opts = pico_driver::BuildOptions {
            target: Some(target),
            ..Default::default()
        };
        let checked = pico_driver::check_file_with(&dir.join("hash.pi"), opts).unwrap();
        assert!(!checked.has_errors(), "{}", checked.render_diagnostics());
        let at = out.join(name);
        std::fs::create_dir_all(&at).unwrap();
        for (kind, file, want) in [
            (pico_driver::LibKind::Static, "libhash.a", &b"!<arch>\n"[..]),
            (pico_driver::LibKind::Shared, shared, magic),
        ] {
            let lib = at.join(file);
            pico_driver::build_library(&checked, &lib, opts, kind)
                .unwrap_or_else(|e| panic!("{name} {file}: {e}"));
            let bytes = std::fs::read(&lib).unwrap();
            assert!(
                bytes.starts_with(want),
                "{name} {file}: not the target's format"
            );
            for sym in [
                "pico_hash",
                "pico_stats",
                "pico_calls",
                "pico_greet",
                "pico_scale",
            ] {
                assert!(
                    bytes.windows(sym.len()).any(|w| w == sym.as_bytes()),
                    "{name} {file}: no `{sym}`"
                );
            }
        }
        if name.starts_with("windows") {
            assert!(at.join("hash.lib").is_file(), "{name}: no import library");
        }
    }
    let _ = std::fs::remove_dir_all(&out);
}
