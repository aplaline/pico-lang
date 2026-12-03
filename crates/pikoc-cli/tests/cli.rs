use std::process::Command;

#[test]
fn version_flag_prints_name_and_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_pikoc"))
        .arg("--version")
        .output()
        .expect("failed to run pikoc");
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        format!("pikoc {}", env!("CARGO_PKG_VERSION"))
    );
}

/// `pikoc fmt` (#79) reads the `project.json` of a file named relatively (`pikoc fmt a.pi`), and
/// adds the blank lines the `blankLines` lint rule asks for when it's on.
#[test]
fn fmt_adds_blank_lines_and_reads_the_project_of_a_relative_file() {
    let dir = std::env::temp_dir().join(format!("pikoc-fmt-blank-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("project.json"),
        r#"{"fmt": {"semicolons": true}, "lint": {"blankLines": true}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("a.pi"),
        "function f(x: int): int {\n  const y = x+1\n  if (y > 2) {\n    return 1\n  }\n  return y\n}\nfunction g(): void {}\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_pikoc"))
        .current_dir(&dir)
        .args(["fmt", "a.pi"])
        .output()
        .expect("run pikoc fmt");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = std::fs::read_to_string(dir.join("a.pi")).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(
        text,
        "function f(x: int): int {\n  const y = x + 1;\n\n  if (y > 2) {\n    return 1\n  }\n\n  return y\n}\n\nfunction g(): void {}\n"
    );
}
