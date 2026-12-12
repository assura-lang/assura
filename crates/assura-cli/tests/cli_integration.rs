//! Integration tests for the `assura` CLI binary.
//!
//! These tests invoke the compiled `assura` binary via `std::process::Command`.
//! Using `env!("CARGO_BIN_EXE_assura")` guarantees Cargo builds the binary
//! before running these tests, so they work in clean environments (issue #47).
//!
//! `check-rust` body-IR encode/CE pairs live in `check_rust_body_ir.rs` (#1352).

mod common;

use common::{assura_bin, unique_temp, workspace_root};
use std::process::Command;

#[test]
fn workspace_root_points_at_repo_not_crate() {
    let root_s = workspace_root();
    let root = std::path::Path::new(&root_s);
    assert!(
        root.join("Cargo.toml").is_file(),
        "workspace_root must contain Cargo.toml: {}",
        root.display()
    );
    assert!(
        root.join("demos").is_dir(),
        "workspace_root must contain demos/ (walk two parents from crates/assura-cli): {}",
        root.display()
    );
}

#[test]
fn build_cli_output_creates_custom_dir() {
    let tmp = unique_temp("assura_r007_custom_output");
    let _ = std::fs::remove_dir_all(&tmp);
    let out = Command::new(assura_bin())
        .args([
            "build",
            "demos/libwebp-huffman.assura",
            "--output",
            tmp.to_str().unwrap(),
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura build");
    assert!(
        out.status.success(),
        "build should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(tmp.join("Cargo.toml").exists(), "Cargo.toml should exist");
    assert!(tmp.join("src/lib.rs").exists(), "src/lib.rs should exist");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn build_cli_default_output_is_generated() {
    let workspace = tempfile::tempdir().expect("failed to create temp dir");
    let workspace_path = workspace.path();
    let demo_src = std::path::Path::new(&workspace_root()).join("demos/libwebp-huffman.assura");
    let demo_dest = workspace_path.join("input.assura");
    std::fs::copy(&demo_src, &demo_dest).unwrap();
    let out = Command::new(assura_bin())
        .args(["build", "input.assura"])
        .current_dir(workspace_path)
        .output()
        .expect("failed to run assura build");
    assert!(
        out.status.success(),
        "build should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        workspace_path.join("generated/Cargo.toml").exists(),
        "default generated/Cargo.toml should exist"
    );
    assert!(
        workspace_path.join("generated/src/lib.rs").exists(),
        "default generated/src/lib.rs should exist"
    );
}

#[test]
fn build_cli_error_on_missing_file() {
    let out = Command::new(assura_bin())
        .args(["build", "nonexistent_file_r007.assura"])
        .output()
        .expect("failed to run assura build");
    assert!(!out.status.success(), "build should fail for missing file");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Error") || stderr.contains("error") || stderr.contains("No such file"),
        "stderr should mention error: {stderr}"
    );
}

// =======================================================================
// P001: Verbose and quiet mode tests
// =======================================================================

#[test]
fn verbose_check_shows_timing() {
    let out = Command::new(assura_bin())
        .args(["check", "--verbose", "demos/libwebp-huffman.assura"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura check --verbose");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Pipeline timing"),
        "should show pipeline timing header: {stderr}"
    );
    assert!(
        stderr.contains("parse:"),
        "should show parse timing: {stderr}"
    );
    assert!(
        stderr.contains("resolve:"),
        "should show resolve timing: {stderr}"
    );
    assert!(
        stderr.contains("typecheck:"),
        "should show typecheck timing: {stderr}"
    );
    assert!(
        stderr.contains("ms"),
        "should show millisecond units: {stderr}"
    );
    assert!(
        stderr.contains("total:"),
        "should show total timing: {stderr}"
    );
}

#[test]
fn quiet_check_suppresses_summary() {
    let out = Command::new(assura_bin())
        .args(["check", "--quiet", "demos/libwebp-huffman.assura"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura check --quiet");
    assert!(out.status.success(), "check should succeed");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("check passed"),
        "quiet mode should not show 'check passed': {stderr}"
    );
    assert!(
        !stderr.contains("Verification"),
        "quiet mode should not show verification summary: {stderr}"
    );
}

#[test]
fn quiet_check_shows_errors() {
    let out = Command::new(assura_bin())
        .args([
            "check",
            "--quiet",
            "tests/fixtures/must_reject/clause_type_error.assura",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura check --quiet on invalid file");
    assert!(!out.status.success(), "check should fail on invalid input");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error"),
        "quiet mode should still show errors: {stderr}"
    );
}

#[test]
fn verbose_short_flag_works() {
    let out = Command::new(assura_bin())
        .args(["check", "-v", "demos/libwebp-huffman.assura"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura check -v");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Pipeline timing"),
        "-v should work like --verbose: {stderr}"
    );
}

/// `check -v` lists contracts that used in-memory IR synthesis (#1364).
#[test]
fn verbose_check_lists_synthesized_heuristic_ir() {
    let tmp = unique_temp("assura_verbose_synth");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("GeX.assura");
    std::fs::write(
        &path,
        r#"
contract GeX {
  input(x: Int)
  output(result: Int)
  ensures { result >= x }
}
"#,
    )
    .unwrap();
    let out = Command::new(assura_bin())
        .args(["check", "--verbose", path.to_str().unwrap()])
        .output()
        .expect("assura check --verbose");
    assert!(
        out.status.success(),
        "check should pass: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("synthesized in-memory") && stderr.contains("GeX"),
        "verbose should list synthesized contracts: {stderr}"
    );
    assert!(
        !stderr.contains("co-located sidecar"),
        "no disk sidecar for this fixture: {stderr}"
    );
}

/// Multi-ensures residual: -v names body driver vs residual ensures (#1370).
#[test]
fn verbose_check_lists_multi_ensures_body_driver_and_residual() {
    let tmp = unique_temp("assura_verbose_multi");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("IncAndBound.assura");
    // Bound residual holds under result == x + 1 (no CE); still not the body driver.
    std::fs::write(
        &path,
        r#"
contract IncAndBound {
  input(x: Int)
  output(result: Int)
  requires { x >= 0 }
  ensures { result >= x }
  ensures { result == x + 1 }
}
"#,
    )
    .unwrap();
    let out = Command::new(assura_bin())
        .args(["check", "--verbose", path.to_str().unwrap()])
        .output()
        .expect("assura check --verbose multi");
    assert!(
        out.status.success(),
        "check should pass: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("synthesized in-memory") && stderr.contains("IncAndBound"),
        "verbose synth list: {stderr}"
    );
    assert!(
        stderr.contains("body from")
            && stderr.contains("ensures#2")
            && stderr.contains("result_eq")
            && stderr.contains("ensures#1")
            && stderr.contains("residual")
            && stderr.contains("not body driver"),
        "verbose should name driver + residual: {stderr}"
    );
}

/// A loose ensures still exits 0, and JSON names the body edit that survived.
#[test]
fn json_check_weak_spec_exits_0() {
    let tmp = unique_temp("assura_weak_spec");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("Double.assura");
    std::fs::write(
        &path,
        "contract Double {\n  input(x: Int)\n  output(result: Int)\n  requires { x >= 0 }\n  ensures { result >= 0 }\n}\n",
    )
    .unwrap();
    std::fs::write(
        tmp.join("Double.ir"),
        "module double {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $1 = load $0 : Int\n    $2 = arith add $0 $1 : Int\n    $result = load $2 : Int\n  }\n}\n",
    )
    .unwrap();
    let out = Command::new(assura_bin())
        .args(["check", "--json", path.to_str().unwrap()])
        .output()
        .expect("assura check --json");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "weak spec must not fail the process: {stderr}\n{stdout}"
    );
    assert!(
        stdout.contains("\"weak_spec\"") && stdout.contains("+ -> -"),
        "json should name the survived mutant: {stdout}"
    );
}

/// JSON check reports IR surface under file_info.ir (agents mirror of -v).
#[test]
fn json_check_includes_file_info_ir_surface() {
    let tmp = unique_temp("assura_json_ir");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("Echo.assura");
    std::fs::write(
        &path,
        r#"
contract Echo {
  input(x: Int)
  output(result: Int)
  ensures { result == x }
}
"#,
    )
    .unwrap();
    let out = Command::new(assura_bin())
        .args(["check", "--json", path.to_str().unwrap()])
        .output()
        .expect("assura check --json");
    assert!(
        out.status.success(),
        "check should pass: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value =
        serde_json::from_str(&stdout).expect(&format!("json parse: {stdout}"));
    let ir = v
        .pointer("/file_info/ir")
        .expect(&format!("file_info.ir missing: {stdout}"));
    let synth = ir
        .get("synthesized")
        .and_then(|a| a.as_array())
        .expect("synthesized array");
    assert!(
        synth.iter().any(|x| x.as_str() == Some("Echo")),
        "Echo in synthesized: {ir}"
    );
    let notes = ir.get("synth_notes").expect("synth_notes");
    let echo_note = notes.get("Echo").and_then(|s| s.as_str()).unwrap_or("");
    assert!(
        echo_note.contains("body from") && echo_note.contains("result_eq"),
        "synth note for Echo: {notes}"
    );
}

#[test]
fn quiet_short_flag_works() {
    let out = Command::new(assura_bin())
        .args(["check", "-q", "demos/libwebp-huffman.assura"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura check -q");
    assert!(out.status.success(), "check should succeed");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("check passed"),
        "-q should work like --quiet: {stderr}"
    );
}

#[test]
fn verbose_build_shows_codegen_timing() {
    let tmp = unique_temp("assura_p001_verbose_build");
    let _ = std::fs::remove_dir_all(&tmp);
    let out = Command::new(assura_bin())
        .args([
            "build",
            "--verbose",
            "demos/libwebp-huffman.assura",
            "--output",
            tmp.to_str().unwrap(),
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura build --verbose");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Pipeline timing"),
        "build --verbose should show timing: {stderr}"
    );
    assert!(
        stderr.contains("codegen:"),
        "build --verbose should show codegen timing: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn quiet_build_suppresses_file_listing() {
    let tmp = unique_temp("assura_p001_quiet_build");
    let _ = std::fs::remove_dir_all(&tmp);
    let out = Command::new(assura_bin())
        .args([
            "build",
            "--quiet",
            "demos/libwebp-huffman.assura",
            "--output",
            tmp.to_str().unwrap(),
            "--no-check",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura build --quiet");
    assert!(
        out.status.success(),
        "build should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !stdout.contains("wrote"),
        "quiet mode should not list files: {stdout}"
    );
    assert!(
        !stdout.contains("OK"),
        "quiet mode should not show OK: {stdout}"
    );
    assert!(
        tmp.join("Cargo.toml").exists(),
        "files should still be generated in quiet mode"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

// =======================================================================
// I003: WASM target tests
// =======================================================================

#[test]
fn build_cli_wasm_target_generates_config() {
    let tmp = unique_temp("assura_i003_wasm");
    let _ = std::fs::remove_dir_all(&tmp);
    let out = Command::new(assura_bin())
        .args([
            "build",
            "demos/libwebp-huffman.assura",
            "--output",
            tmp.to_str().unwrap(),
            "--target",
            "wasm",
            "--no-check",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura build");
    assert!(
        out.status.success(),
        "build --target wasm should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cargo_config = tmp.join(".cargo/config.toml");
    assert!(
        cargo_config.exists(),
        ".cargo/config.toml should exist for WASM target"
    );
    let content = std::fs::read_to_string(&cargo_config).unwrap();
    assert!(
        content.contains("wasm32-wasip1"),
        ".cargo/config.toml should set wasm32-wasip1 target"
    );
    let cargo_toml = std::fs::read_to_string(tmp.join("Cargo.toml")).unwrap();
    assert!(
        cargo_toml.contains("wasm32-wasip1"),
        "Cargo.toml should mention WASM target"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn build_cli_native_target_no_cargo_config() {
    let tmp = unique_temp("assura_i003_native");
    let _ = std::fs::remove_dir_all(&tmp);
    let out = Command::new(assura_bin())
        .args([
            "build",
            "demos/libwebp-huffman.assura",
            "--output",
            tmp.to_str().unwrap(),
            "--no-check",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura build");
    assert!(
        out.status.success(),
        "build should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let cargo_config = tmp.join(".cargo/config.toml");
    assert!(
        !cargo_config.exists(),
        ".cargo/config.toml should NOT exist for native target"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

// =======================================================================
// Issue #49: Audit command integration tests
// =======================================================================

/// Create a minimal Rust crate for audit testing.
fn create_test_crate(dir: &std::path::Path) {
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"test-crate\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "pub fn add(a: i64, b: i64) -> i64 { a + b }\npub fn greet(name: &str) -> String { format!(\"Hello, {name}\") }\n",
    )
    .unwrap();
}

#[test]
fn audit_human_output_shows_summary() {
    let tmp = unique_temp("assura_audit_human");
    let _ = std::fs::remove_dir_all(&tmp);
    create_test_crate(&tmp);

    let out = Command::new(assura_bin())
        .args(["audit", tmp.to_str().unwrap(), "--depth", "shallow"])
        .output()
        .expect("failed to run assura audit");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    // Should show summary line with function count
    assert!(
        stdout.contains("AUDIT SUMMARY") || stderr.contains("Scanning"),
        "audit should show summary or scanning info:\nstdout: {stdout}\nstderr: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn audit_json_output_is_valid() {
    let tmp = unique_temp("assura_audit_json");
    let _ = std::fs::remove_dir_all(&tmp);
    create_test_crate(&tmp);

    let out = Command::new(assura_bin())
        .args([
            "audit",
            tmp.to_str().unwrap(),
            "--format",
            "json",
            "--depth",
            "shallow",
        ])
        .output()
        .expect("failed to run assura audit");
    let stdout = String::from_utf8_lossy(&out.stdout);
    // JSON output should be valid JSON with expected fields
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{stdout}"));
    assert!(
        parsed.get("functions_scanned").is_some(),
        "JSON should have functions_scanned"
    );
    assert!(
        parsed.get("files_scanned").is_some(),
        "JSON should have files_scanned"
    );
    assert!(
        parsed.get("results").is_some(),
        "JSON should have results array"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn audit_no_cargo_toml_fails() {
    let tmp = unique_temp("assura_audit_no_cargo");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let out = Command::new(assura_bin())
        .args(["audit", tmp.to_str().unwrap()])
        .output()
        .expect("failed to run assura audit");
    assert!(
        !out.status.success(),
        "audit should fail without Cargo.toml"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Cargo.toml"),
        "should mention missing Cargo.toml: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `audit --json` without Cargo.toml must emit JSON (`error: no_cargo_toml`).
#[test]
fn audit_no_cargo_toml_json() {
    let tmp = unique_temp("assura_audit_no_cargo_json");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let out = Command::new(assura_bin())
        .args(["audit", tmp.to_str().unwrap(), "--json"])
        .output()
        .expect("failed to run assura audit --json");
    assert_eq!(
        out.status.code(),
        Some(2),
        "audit --json without Cargo.toml should exit 2: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "audit --json missing Cargo.toml must be JSON: {e}\nstdout={stdout}\nstderr={stderr}"
        )
    });
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"], "no_cargo_toml", "{v}");
    assert!(
        !stderr.contains("no Cargo.toml"),
        "human audit error must not leak under --json: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn audit_empty_src_fails() {
    let tmp = unique_temp("assura_audit_empty_src");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("src")).unwrap();
    std::fs::write(
        tmp.join("Cargo.toml"),
        "[package]\nname = \"empty\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    // src/ exists but has no .rs files

    let out = Command::new(assura_bin())
        .args(["audit", tmp.to_str().unwrap()])
        .output()
        .expect("failed to run assura audit");
    assert!(!out.status.success(), "audit should fail with no .rs files");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn audit_max_functions_limits_output() {
    let tmp = unique_temp("assura_audit_max_fn");
    let _ = std::fs::remove_dir_all(&tmp);
    create_test_crate(&tmp);
    // Add more functions
    std::fs::write(
        tmp.join("src/lib.rs"),
        "pub fn f1(x: i64) -> i64 { x }\npub fn f2(x: i64) -> i64 { x }\npub fn f3(x: i64) -> i64 { x }\npub fn f4(x: i64) -> i64 { x }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args([
            "audit",
            tmp.to_str().unwrap(),
            "--format",
            "json",
            "--max-functions",
            "2",
            "--depth",
            "shallow",
        ])
        .output()
        .expect("failed to run assura audit");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{stdout}"));
    let scanned = parsed["functions_scanned"].as_u64().unwrap();
    assert!(
        scanned <= 2,
        "max-functions=2 should limit to 2 functions, got {scanned}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn audit_medium_depth_adds_heuristics() {
    let tmp = unique_temp("assura_audit_medium");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("src")).unwrap();
    std::fs::write(
        tmp.join("Cargo.toml"),
        "[package]\nname = \"test-med\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    // Function with index param should get bounds heuristic at medium depth
    std::fs::write(
        tmp.join("src/lib.rs"),
        "pub fn get_item(data: &[u8], index: usize) -> u8 { data[index] }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args([
            "audit",
            tmp.to_str().unwrap(),
            "--depth",
            "medium",
            "--format",
            "json",
        ])
        .output()
        .expect("failed to run assura audit");
    // Should complete (even if verification produces findings)
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{stdout}"));
    assert!(
        parsed.get("functions_scanned").is_some(),
        "medium depth audit should produce JSON output"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

// =======================================================================
// Issue #96: doctor command integration tests
// =======================================================================

#[test]
fn doctor_exits_zero() {
    let out = Command::new(assura_bin())
        .arg("doctor")
        .output()
        .expect("failed to run assura doctor");
    assert!(
        out.status.success(),
        "doctor should exit 0 when deps are present: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn doctor_output_contains_rustc() {
    let out = Command::new(assura_bin())
        .arg("doctor")
        .output()
        .expect("failed to run assura doctor");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("rustc"),
        "doctor output should mention rustc: {stdout}"
    );
}

#[test]
fn doctor_json_marks_toolchain_and_solver_clis_optional() {
    let out = Command::new(assura_bin())
        .args(["doctor", "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura doctor --json");
    assert!(
        out.status.success(),
        "doctor should exit 0 even when optional CLIs are missing: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).expect("doctor json");
    assert_eq!(v["ok"], true, "doctor json ok: {v}");
    let checks = v["checks"].as_array().expect("checks");
    for name in ["rustc", "cargo", "z3", "cvc5"] {
        let row = checks
            .iter()
            .find(|c| c["name"] == name)
            .unwrap_or_else(|| panic!("missing check {name}"));
        assert_eq!(
            row["required"], false,
            "{name} should be optional (assura check links Z3; rustc is for build): {row}"
        );
    }
}

#[test]
fn doctor_output_contains_z3() {
    let out = Command::new(assura_bin())
        .arg("doctor")
        .output()
        .expect("failed to run assura doctor");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("z3"),
        "doctor output should mention z3: {stdout}"
    );
}

// =======================================================================
// Issue #96: coverage command integration tests
// =======================================================================

/// Create a Rust crate with public functions and matching .assura contracts.
fn create_coverage_test_crate(dir: &std::path::Path) {
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("contracts")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"cov-test\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "pub fn add(a: i64, b: i64) -> i64 { a + b }\npub fn sub(a: i64, b: i64) -> i64 { a - b }\npub fn mul(a: i64, b: i64) -> i64 { a * b }\n",
    )
    .unwrap();
    // Contract covering only `add`
    std::fs::write(
        dir.join("contracts/math.assura"),
        "contract add {\n    input(a: Int, b: Int)\n    output(result: Int)\n    ensures { result == a + b }\n}\n",
    )
    .unwrap();
}

#[test]
fn coverage_human_output() {
    let tmp = unique_temp("assura_cov_human");
    let _ = std::fs::remove_dir_all(&tmp);
    create_coverage_test_crate(&tmp);

    let out = Command::new(assura_bin())
        .args(["coverage", tmp.to_str().unwrap()])
        .output()
        .expect("failed to run assura coverage");
    assert!(
        out.status.success(),
        "coverage should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Contract Coverage"),
        "should show coverage header: {stdout}"
    );
    assert!(
        stdout.contains("With contracts"),
        "should show covered count: {stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn coverage_json_output_structure() {
    let tmp = unique_temp("assura_cov_json");
    let _ = std::fs::remove_dir_all(&tmp);
    create_coverage_test_crate(&tmp);

    let out = Command::new(assura_bin())
        .args(["coverage", tmp.to_str().unwrap(), "--format", "json"])
        .output()
        .expect("failed to run assura coverage --format json");
    assert!(
        out.status.success(),
        "coverage json should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{stdout}"));
    assert!(
        parsed.get("total_functions").is_some(),
        "JSON should have total_functions"
    );
    assert!(parsed.get("covered").is_some(), "JSON should have covered");
    assert!(
        parsed.get("coverage_percent").is_some(),
        "JSON should have coverage_percent"
    );
    assert!(
        parsed.get("covered_functions").is_some(),
        "JSON should have covered_functions"
    );
    assert!(
        parsed.get("uncovered_functions").is_some(),
        "JSON should have uncovered_functions"
    );
    // Verify counts: 1 covered (add), 2 uncovered (sub, mul)
    assert_eq!(parsed["covered"].as_u64().unwrap(), 1);
    assert_eq!(parsed["total_functions"].as_u64().unwrap(), 3);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn coverage_min_coverage_fails_when_below() {
    let tmp = unique_temp("assura_cov_min_fail");
    let _ = std::fs::remove_dir_all(&tmp);
    create_coverage_test_crate(&tmp);

    // 1 out of 3 = 33.3%, requiring 90% should fail
    let out = Command::new(assura_bin())
        .args(["coverage", tmp.to_str().unwrap(), "--min-coverage", "90"])
        .output()
        .expect("failed to run assura coverage --min-coverage");
    assert!(
        !out.status.success(),
        "coverage should fail when below min threshold"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn coverage_min_coverage_passes_when_above() {
    let tmp = unique_temp("assura_cov_min_pass");
    let _ = std::fs::remove_dir_all(&tmp);
    create_coverage_test_crate(&tmp);

    // 1 out of 3 = 33.3%, requiring 10% should pass
    let out = Command::new(assura_bin())
        .args(["coverage", tmp.to_str().unwrap(), "--min-coverage", "10"])
        .output()
        .expect("failed to run assura coverage --min-coverage");
    assert!(
        out.status.success(),
        "coverage should pass when above min threshold: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn coverage_no_src_dir_fails() {
    let tmp = unique_temp("assura_cov_no_src");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let out = Command::new(assura_bin())
        .args(["coverage", tmp.to_str().unwrap()])
        .output()
        .expect("failed to run assura coverage");
    assert!(!out.status.success(), "coverage should fail without src/");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("src/"),
        "should mention missing src/: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

// =======================================================================
// Issue #96: agent-instructions command integration tests
// =======================================================================

#[test]
fn agent_instructions_exits_zero() {
    let out = Command::new(assura_bin())
        .arg("agent-instructions")
        .output()
        .expect("failed to run assura agent-instructions");
    assert!(
        out.status.success(),
        "agent-instructions should exit 0: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn agent_instructions_contains_type_mapping() {
    let out = Command::new(assura_bin())
        .arg("agent-instructions")
        .output()
        .expect("failed to run assura agent-instructions");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Type Mapping"),
        "should contain 'Type Mapping': {stdout}"
    );
}

#[test]
fn agent_instructions_contains_cli_commands() {
    let out = Command::new(assura_bin())
        .arg("agent-instructions")
        .output()
        .expect("failed to run assura agent-instructions");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("CLI Commands"),
        "should contain 'CLI Commands': {stdout}"
    );
}

#[test]
fn agent_instructions_contains_contract_syntax() {
    let out = Command::new(assura_bin())
        .arg("agent-instructions")
        .output()
        .expect("failed to run assura agent-instructions");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Contract Syntax"),
        "should contain 'Contract Syntax': {stdout}"
    );
}

// =======================================================================
// Issue #96: completions command integration tests
// =======================================================================

#[test]
fn completions_zsh_exits_zero() {
    let out = Command::new(assura_bin())
        .args(["completions", "zsh"])
        .output()
        .expect("failed to run assura completions zsh");
    assert!(
        out.status.success(),
        "completions zsh should exit 0: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn completions_zsh_output_is_valid() {
    let out = Command::new(assura_bin())
        .args(["completions", "zsh"])
        .output()
        .expect("failed to run assura completions zsh");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("compdef") || stdout.contains("_assura"),
        "zsh completions should contain compdef or _assura: {}",
        &stdout[..stdout.len().min(200)]
    );
}

#[test]
fn completions_bash_exits_zero() {
    let out = Command::new(assura_bin())
        .args(["completions", "bash"])
        .output()
        .expect("failed to run assura completions bash");
    assert!(
        out.status.success(),
        "completions bash should exit 0: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn completions_fish_exits_zero() {
    let out = Command::new(assura_bin())
        .args(["completions", "fish"])
        .output()
        .expect("failed to run assura completions fish");
    assert!(
        out.status.success(),
        "completions fish should exit 0: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Issue #974: `completions --json` must emit JSON, not a bare shell script.
#[test]
fn completions_bash_json_is_parseable() {
    let out = Command::new(assura_bin())
        .args(["completions", "bash", "--json"])
        .output()
        .expect("failed to run assura completions bash --json");
    assert!(
        out.status.success(),
        "completions bash --json should exit 0: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value =
        serde_json::from_str(&stdout).expect("completions --json stdout must be JSON");
    assert_eq!(v["command"], "completions");
    assert_eq!(v["shell"], "bash");
    let script = v["script"].as_str().expect("script field must be a string");
    assert!(
        script.contains("_assura") || script.contains("assura"),
        "script should contain completion body: {}",
        &script[..script.len().min(120)]
    );
    // Must not look like a bare bash function at the start of stdout
    assert!(
        stdout.trim_start().starts_with('{'),
        "JSON mode must start with object, got: {}",
        &stdout[..stdout.len().min(80)]
    );
}

// =======================================================================
// Issue #96: explain command integration tests
// =======================================================================

#[test]
fn explain_valid_code_exits_zero() {
    let out = Command::new(assura_bin())
        .args(["explain", "A01001"])
        .output()
        .expect("failed to run assura explain");
    assert!(
        out.status.success(),
        "explain A01001 should exit 0: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn explain_valid_code_shows_info() {
    let out = Command::new(assura_bin())
        .args(["explain", "A01001"])
        .output()
        .expect("failed to run assura explain");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("A01001"),
        "explain output should contain the error code: {stdout}"
    );
    assert!(
        stdout.contains("Example"),
        "explain output should contain an example: {stdout}"
    );
    assert!(
        stdout.contains("How to fix"),
        "explain output should contain fix guidance: {stdout}"
    );
}

#[test]
fn explain_invalid_code_exits_nonzero() {
    let out = Command::new(assura_bin())
        .args(["explain", "XXXXX"])
        .output()
        .expect("failed to run assura explain XXXXX");
    assert!(!out.status.success(), "explain XXXXX should exit non-zero");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Unknown error code"),
        "should say unknown code: {stderr}"
    );
}

#[test]
fn explain_lists_known_codes_on_failure() {
    let out = Command::new(assura_bin())
        .args(["explain", "XXXXX"])
        .output()
        .expect("failed to run assura explain XXXXX");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Unknown error code"),
        "should say unknown code: {stderr}"
    );
}

/// Unknown near-miss codes should suggest a neighbor, not dump the catalog.
#[test]
fn explain_unknown_code_suggests_close_match() {
    let out = Command::new(assura_bin())
        .args(["explain", "A0300"])
        .output()
        .expect("failed to run assura explain A0300");
    assert!(
        !out.status.success(),
        "unknown code should exit non-zero: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let combined = format!("{stdout}{stderr}");
    assert!(
        combined.to_ascii_lowercase().contains("did you mean"),
        "should suggest a close match: stdout={stdout} stderr={stderr}"
    );
    assert!(
        combined.contains("A03001")
            || combined.contains("A03002")
            || combined.contains("A03005")
            || combined.contains("A03006"),
        "suggestion should be a nearby A03xxx code: stdout={stdout} stderr={stderr}"
    );
    assert!(
        !combined.contains("Known error codes"),
        "must not dump the entire catalog: stderr={stderr}"
    );
}

/// Unknown --llm-provider must not silently become Anthropic.
#[test]
fn unknown_llm_provider_suggests_openai() {
    let tmp = unique_temp("assura_llm_provider_typo");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("plain.rs");
    std::fs::write(&src, "fn foo(x: i32) -> i32 { x }\n").unwrap();

    let out = Command::new(assura_bin())
        .args([
            "check-rust",
            src.to_str().unwrap(),
            "--suggest",
            "--llm-provider",
            "openaii",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust with typo provider");
    let _ = std::fs::remove_dir_all(&tmp);
    assert_ne!(
        out.status.code(),
        Some(0),
        "unknown provider must exit non-zero: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .to_ascii_lowercase();
    assert!(
        combined.contains("did you mean") && combined.contains("openai"),
        "should suggest openai for openaii: {combined}"
    );
}

// =======================================================================
// diff (#86)
// =======================================================================

#[test]
fn diff_identical_files_exits_zero() {
    let root = workspace_root();
    let demo = format!("{root}/demos/libwebp-huffman.assura");
    let out = Command::new(assura_bin())
        .args(["diff", &demo, &demo])
        .output()
        .expect("failed to run assura diff");
    assert!(out.status.success(), "diff of same file should exit 0");
}

#[test]
fn diff_different_files_exits_one() {
    let root = workspace_root();
    let out = Command::new(assura_bin())
        .args([
            "diff",
            &format!("{root}/demos/libwebp-huffman.assura"),
            &format!("{root}/demos/zlib-inflate.assura"),
        ])
        .output()
        .expect("failed to run assura diff");
    assert_eq!(
        out.status.code(),
        Some(1),
        "diff of different files should exit 1"
    );
}

#[test]
fn diff_missing_file_exits_two() {
    let tmp = unique_temp("assura_diff_missing");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let old = tmp.join("old.assura");
    std::fs::write(&old, "contract Pos {\n  requires { x > 0 }\n}\n").unwrap();
    let missing = tmp.join("nope.assura");
    let out = Command::new(assura_bin())
        .args(["diff", old.to_str().unwrap(), missing.to_str().unwrap()])
        .output()
        .expect("failed to run assura diff");
    assert_eq!(
        out.status.code(),
        Some(2),
        "a missing file must not look like a structural diff (exit 1): {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("Error reading"),
        "stderr should name the read failure: {err}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn diff_json_output_is_valid() {
    let root = workspace_root();
    let out = Command::new(assura_bin())
        .args([
            "diff",
            &format!("{root}/demos/libwebp-huffman.assura"),
            &format!("{root}/demos/zlib-inflate.assura"),
            "--format",
            "json",
        ])
        .output()
        .expect("failed to run assura diff --format json");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{stdout}"));
    assert!(
        parsed.get("changes").is_some(),
        "JSON should have changes array"
    );
    assert_eq!(
        parsed["identical"].as_bool(),
        Some(false),
        "should report not identical"
    );
}

// =======================================================================
// diff --verify (#212)
// =======================================================================

#[test]
fn diff_verify_identical_exits_zero() {
    let root = workspace_root();
    let demo = format!("{root}/demos/libwebp-huffman.assura");
    let out = Command::new(assura_bin())
        .args(["diff", "--verify", &demo, &demo])
        .output()
        .expect("failed to run assura diff --verify");
    assert!(
        out.status.success(),
        "diff --verify of same file should exit 0: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn diff_verify_compatible_evolution_exits_zero() {
    let root = workspace_root();
    let old_file = format!("{root}/tests/fixtures/diff_verify_old.assura");
    let new_file = format!("{root}/tests/fixtures/diff_verify_new_compat.assura");
    let out = Command::new(assura_bin())
        .args(["diff", "--verify", &old_file, &new_file])
        .output()
        .expect("failed to run assura diff --verify (compatible)");
    assert!(
        out.status.success(),
        "compatible evolution (weakened precondition) should exit 0: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn diff_verify_incompatible_evolution_exits_nonzero() {
    let root = workspace_root();
    let old_file = format!("{root}/tests/fixtures/diff_verify_old.assura");
    let new_file = format!("{root}/tests/fixtures/diff_verify_new_incompat.assura");
    let out = Command::new(assura_bin())
        .args(["diff", "--verify", &old_file, &new_file])
        .output()
        .expect("failed to run assura diff --verify (incompatible)");
    assert!(
        !out.status.success(),
        "incompatible evolution (strengthened precondition) should exit non-zero"
    );
}

#[test]
fn diff_verify_json_output_has_evolution() {
    let root = workspace_root();
    let old_file = format!("{root}/tests/fixtures/diff_verify_old.assura");
    let new_file = format!("{root}/tests/fixtures/diff_verify_new_compat.assura");
    let out = Command::new(assura_bin())
        .args(["diff", "--verify", "--format", "json", &old_file, &new_file])
        .output()
        .expect("failed to run assura diff --verify --format json");
    let stdout = String::from_utf8_lossy(&out.stdout);
    // The output includes both the structural diff JSON and the evolution
    // verification JSON (two separate JSON documents on stdout).
    assert!(
        stdout.contains("evolution") && stdout.contains("compatible"),
        "JSON output should include evolution verification results: {stdout}"
    );
}

// =======================================================================
// repl (#91)
// =======================================================================

#[test]
fn repl_quit_command_exits_zero() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(assura_bin())
        .arg("repl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to start assura repl");

    child.stdin.as_mut().unwrap().write_all(b":quit\n").unwrap();

    let out = child.wait_with_output().expect("failed to wait on repl");
    assert!(out.status.success(), "repl :quit should exit 0");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Assura REPL"),
        "should show banner on stdout"
    );
}

/// Bare `quit` / `help` under --json must not be parsed as contract source.
#[test]
fn repl_json_bare_help_and_quit() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(assura_bin())
        .args(["repl", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to start assura repl --json");

    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"help\nquit\n")
        .unwrap();

    let out = child.wait_with_output().expect("failed to wait on repl");
    assert!(out.status.success(), "repl json help/quit should exit 0");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut saw_help = false;
    let mut saw_quit = false;
    for line in stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let v: serde_json::Value =
            serde_json::from_str(line).unwrap_or_else(|e| panic!("NDJSON line: {e}\n{line}"));
        if v["command"] == "help" {
            saw_help = true;
            assert_eq!(v["ok"], true);
            assert!(v["commands"].is_array());
        }
        if v["command"] == "quit" {
            saw_quit = true;
        }
        // Must not treat "help" as a contract declaration
        assert!(
            v.get("declarations").is_none()
                || !v["declarations"]
                    .as_array()
                    .map(|a| a.iter().any(|x| x.as_str() == Some("help ")))
                    .unwrap_or(false),
            "must not parse help as contract: {line}"
        );
    }
    assert!(saw_help, "expected help NDJSON object, got: {stdout}");
    assert!(saw_quit, "expected quit NDJSON object, got: {stdout}");
}

#[test]
fn repl_type_command_maps_rust_types() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(assura_bin())
        .arg("repl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to start assura repl");

    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b":type Vec<i64>\n:quit\n")
        .unwrap();

    let out = child.wait_with_output().expect("failed to wait on repl");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("List<Int>"),
        "should map Vec<i64> to List<Int>, got: {stdout}"
    );
}

#[test]
fn repl_explain_command_shows_error_info() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(assura_bin())
        .arg("repl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to start assura repl");

    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b":explain A03001\n:quit\n")
        .unwrap();

    let out = child.wait_with_output().expect("failed to wait on repl");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("A03001"),
        "should show error code info, got: {stdout}"
    );
}

#[test]
fn repl_load_parses_file() {
    use std::io::Write;
    use std::process::Stdio;

    let root = workspace_root();
    let mut child = Command::new(assura_bin())
        .arg("repl")
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to start assura repl");

    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b":load demos/libwebp-huffman.assura\n:quit\n")
        .unwrap();

    let out = child.wait_with_output().expect("failed to wait on repl");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("OK  ") || stdout.contains("VERIFIED"),
        "should load and report success for demo file, got: {stdout}"
    );
}

// =======================================================================
// MCP server (#89)
// =======================================================================

fn mcp_call(messages: &[&str]) -> Vec<String> {
    use std::io::Write;
    use std::process::Stdio;

    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1.0"}}}"#;
    let notif = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;

    let mut child = Command::new(assura_bin())
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to start assura mcp");

    let stdin = child.stdin.as_mut().unwrap();
    stdin.write_all(init.as_bytes()).unwrap();
    stdin.write_all(b"\n").unwrap();
    stdin.write_all(notif.as_bytes()).unwrap();
    stdin.write_all(b"\n").unwrap();
    for msg in messages {
        stdin.write_all(msg.as_bytes()).unwrap();
        stdin.write_all(b"\n").unwrap();
    }
    drop(child.stdin.take());

    let out = child.wait_with_output().expect("failed to wait on mcp");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(String::from)
        .collect()
}

#[test]
fn mcp_tools_list_returns_all_tools() {
    let lines = mcp_call(&[r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#]);
    assert!(lines.len() >= 2, "expected at least 2 response lines");
    let tools_line = &lines[1];
    let parsed: serde_json::Value = serde_json::from_str(tools_line)
        .unwrap_or_else(|e| panic!("invalid JSON: {e}\n{tools_line}"));
    let tools = parsed["result"]["tools"]
        .as_array()
        .expect("tools should be an array");
    let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"assura_check"), "missing assura_check");
    assert!(names.contains(&"assura_explain"), "missing assura_explain");
    assert!(
        names.contains(&"assura_type_map"),
        "missing assura_type_map"
    );
    assert!(names.contains(&"assura_infer"), "missing assura_infer");
    assert!(
        names.contains(&"assura_ir_prompt"),
        "missing assura_ir_prompt"
    );
    let ir_verify = tools
        .iter()
        .find(|t| t["name"] == "assura_ir_verify")
        .expect("missing assura_ir_verify");
    let description = ir_verify["description"]
        .as_str()
        .expect("assura_ir_verify description");
    assert!(
        !description.contains("until all clauses verify"),
        "assura_ir_verify must not tell agents to resubmit until every clause verifies: {description}"
    );
    assert!(
        description.contains("Counterexample") || description.contains("Unknown"),
        "assura_ir_verify must mention Counterexample or Unknown: {description}"
    );
}

#[test]
fn ir_prompt_command_lists_decls() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/test_basic.assura"
    );
    let out = Command::new(assura_bin())
        .args(["ir-prompt", fixture, "--list"])
        .output()
        .expect("spawn assura ir-prompt --list");
    assert!(
        out.status.success(),
        "ir-prompt --list failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !stdout.trim().is_empty(),
        "expected at least one declaration name"
    );
}

#[test]
fn ir_prompt_command_requires_decl_when_multiple_jobs() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/test_basic.assura"
    );
    let list_out = Command::new(assura_bin())
        .args(["ir-prompt", fixture, "--list"])
        .output()
        .expect("spawn assura ir-prompt --list");
    let decl_count = String::from_utf8_lossy(&list_out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count();
    if decl_count <= 1 {
        return;
    }

    let out = Command::new(assura_bin())
        .args(["ir-prompt", fixture])
        .output()
        .expect("spawn assura ir-prompt without --decl");
    assert!(
        !out.status.success(),
        "expected failure when multiple decls and no --decl"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--decl") || stderr.contains("--list"),
        "stderr should mention --decl or --list, got: {stderr}"
    );
}

#[test]
fn ir_prompt_command_emits_prompt_for_named_decl() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/test_basic.assura"
    );
    let list_out = Command::new(assura_bin())
        .args(["ir-prompt", fixture, "--list"])
        .output()
        .expect("spawn assura ir-prompt --list");
    let first_decl = String::from_utf8_lossy(&list_out.stdout)
        .lines()
        .next()
        .expect("fixture should have a decl")
        .trim()
        .to_string();

    let out = Command::new(assura_bin())
        .args(["ir-prompt", fixture, "--decl", &first_decl])
        .output()
        .expect("spawn assura ir-prompt --decl");
    assert!(
        out.status.success(),
        "ir-prompt --decl failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Instruction reference"),
        "prompt should include IR syntax reference"
    );
    assert!(
        stdout.contains(&first_decl),
        "prompt should mention declaration {first_decl}"
    );
    assert!(
        !stdout.contains("```\n// Generated IR"),
        "heuristic starter must not be wrapped in markdown fences"
    );
}

#[test]
fn mcp_ir_prompt_tool_returns_json() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/test_basic.assura"
    );
    let source = std::fs::read_to_string(fixture).expect("read ir-prompt fixture");
    let list_out = Command::new(assura_bin())
        .args(["ir-prompt", fixture, "--list"])
        .output()
        .expect("spawn assura ir-prompt --list");
    let first_decl = String::from_utf8_lossy(&list_out.stdout)
        .lines()
        .next()
        .expect("fixture should have a decl")
        .trim()
        .to_string();

    // Inline `source` is not MCP-jailed; absolute `file` paths are rejected.
    let call = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "tools/call",
        "params": {
            "name": "assura_ir_prompt",
            "arguments": {
                "source": source,
                "decl": first_decl,
            }
        }
    })
    .to_string();
    let lines = mcp_call(&[&call]);
    let response = lines.last().expect("should have response");
    let parsed: serde_json::Value =
        serde_json::from_str(response).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{response}"));
    let text = parsed["result"]["content"][0]["text"]
        .as_str()
        .expect("should have text content");
    let json: serde_json::Value =
        serde_json::from_str(text).unwrap_or_else(|e| panic!("invalid tool JSON: {e}\n{text}"));
    assert!(json["prompts"].is_array(), "expected prompts array");
    assert!(
        json["prompts"][0]["prompt"]
            .as_str()
            .is_some_and(|p| p.contains("Instruction reference")),
        "prompt should include IR reference"
    );
}

#[test]
fn mcp_type_map_tool_returns_mapping() {
    let lines = mcp_call(&[
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"assura_type_map","arguments":{"rust_type":"Vec<i64>"}}}"#,
    ]);
    let response = lines.last().expect("should have response");
    let parsed: serde_json::Value =
        serde_json::from_str(response).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{response}"));
    let text = parsed["result"]["content"][0]["text"]
        .as_str()
        .expect("should have text content");
    assert!(
        text.contains("List<Int>"),
        "should map Vec<i64> to List<Int>, got: {text}"
    );
}

#[test]
fn mcp_explain_tool_returns_error_info() {
    let lines = mcp_call(&[
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"assura_explain","arguments":{"code":"A03001"}}}"#,
    ]);
    let response = lines.last().expect("should have response");
    let parsed: serde_json::Value =
        serde_json::from_str(response).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{response}"));
    let text = parsed["result"]["content"][0]["text"]
        .as_str()
        .expect("should have text content");
    assert!(
        text.contains("A03001") && text.contains("Type mismatch"),
        "should contain error info, got: {text}"
    );
}

// =======================================================================
// check-rust: inline contract annotation verification
// =======================================================================

#[test]
fn infer_rust_detects_division() {
    let tmp = unique_temp("assura_infer_div");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("div.rs"),
        "fn divide(a: i64, b: i64) -> i64 { a / b }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["infer", "--dry-run", tmp.join("div.rs").to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("@requires b != 0"),
        "should suggest division guard, got: {stdout}"
    );
}

#[test]
fn infer_rust_focus_filter() {
    let tmp = unique_temp("assura_infer_focus");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("mixed.rs"),
        r#"
fn divide(a: i64, b: i64) -> i64 { a / b }
fn get(items: &[i32], idx: usize) -> i32 { items[idx] }
"#,
    )
    .unwrap();

    // Focus on division only
    let out = Command::new(assura_bin())
        .args([
            "infer",
            "--dry-run",
            "--focus",
            "division",
            tmp.join("mixed.rs").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("[division]"),
        "should contain division pattern, got: {stdout}"
    );
    assert!(
        !stdout.contains("[index]"),
        "should NOT contain index pattern when focused on division, got: {stdout}"
    );
}

#[test]
fn infer_rust_detects_unwrap() {
    let tmp = unique_temp("assura_infer_unwrap");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("unwrap.rs"),
        "fn get_val(r: Result<i32, String>) -> i32 { r.unwrap() }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args([
            "infer",
            "--dry-run",
            tmp.join("unwrap.rs").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("[unwrap]") || stdout.contains("is_some"),
        "should detect unwrap pattern, got: {stdout}"
    );
}

/// `infer --function` on a .rs file with two risk-pattern fns must emit only
/// the named function (the .rs heuristic path used to ignore --function).
#[test]
fn infer_rust_function_filter() {
    let tmp = unique_temp("assura_infer_fn_filter");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("two.rs"),
        r#"
fn divide(a: i64, b: i64) -> i64 { a / b }
fn get(items: &[i32], idx: usize) -> i32 { items[idx] }
"#,
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args([
            "infer",
            "--json",
            "--function",
            "divide",
            tmp.join("two.rs").to_str().unwrap(),
        ])
        .output()
        .expect("failed to run assura infer --function");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "infer --function divide should succeed: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("infer --json --function must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    let empty: Vec<serde_json::Value> = Vec::new();
    let names: Vec<String> = v["suggestions"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .filter_map(|s| {
            s.get("function")
                .and_then(|n| n.as_str())
                .map(str::to_string)
        })
        .collect();
    assert!(
        names.iter().any(|n| n == "divide"),
        "should emit divide only, got names={names:?} json={v}"
    );
    assert!(
        !names.iter().any(|n| n == "get"),
        "--function divide must not emit get, got names={names:?} json={v}"
    );
    let text = v["text"].as_str().unwrap_or("");
    assert!(
        !text.contains("get") && !stdout.contains("[index]"),
        "human/text payload must not mention get/index: {v}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Default `.rs` infer with no unwrap/div/index (and no `-o`) is vacuous, not
/// a silent success-with-zero-work.
#[test]
fn infer_rust_no_risk_is_vacuous() {
    let tmp = unique_temp("assura_infer_vacuous");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("safe.rs"),
        "fn add(a: i64, b: i64) -> i64 { a + b }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["infer", "--json", tmp.join("safe.rs").to_str().unwrap()])
        .output()
        .expect("failed to run assura infer --json on no-risk file");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "vacuous infer should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("infer --json no-risk must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["vacuous"], true, "{v}");
    assert_eq!(v["suggestion_count"], 0, "{v}");
    assert_eq!(
        v["success"], true,
        "vacuous infer is empty work, not a failure: {v}"
    );
    let reason = v["vacuous_reason"].as_str().unwrap_or("");
    assert!(
        !reason.is_empty(),
        "vacuous infer must set vacuous_reason: {v}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Legacy (non-`.rs`) infer with no function signatures is vacuous success.
/// Must exit 0 with `success`/`vacuous` true (not JSON success then exit 1).
#[test]
fn infer_assura_no_functions_json_is_vacuous() {
    let tmp = unique_temp("assura_infer_assura_vacuous");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("empty.assura"), "// no functions\n").unwrap();

    let out = Command::new(assura_bin())
        .args([
            "infer",
            "--json",
            tmp.join("empty.assura").to_str().unwrap(),
        ])
        .output()
        .expect("failed to run assura infer --json on empty .assura");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "vacuous infer on .assura should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("infer --json empty .assura must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(
        v["success"], true,
        "vacuous infer is empty work, not a failure: {v}"
    );
    assert_eq!(v["vacuous"], true, "{v}");
    assert_eq!(v["function_count"], 0, "{v}");
    let reason = v["vacuous_reason"].as_str().unwrap_or("");
    assert!(
        !reason.is_empty(),
        "vacuous infer must set vacuous_reason: {v}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn infer_assura_no_functions_human_hints() {
    let tmp = unique_temp("assura_infer_assura_human");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("empty.assura"), "// no functions\n").unwrap();

    let out = Command::new(assura_bin())
        .args(["infer", tmp.join("empty.assura").to_str().unwrap()])
        .output()
        .expect("failed to run assura infer on empty .assura");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let combined = format!("{stdout}{stderr}");
    assert_eq!(
        out.status.code(),
        Some(0),
        "vacuous infer should exit 0: stdout={stdout} stderr={stderr}"
    );
    assert!(
        combined.contains("hint: make the function pub, or pass --function NAME"),
        "no-function infer must hint at pub/--function: {combined}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn infer_rust_no_risk_human_hints() {
    let tmp = unique_temp("assura_infer_norisk_human");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("safe.rs"),
        "pub fn add(a: i64, b: i64) -> i64 { a + b }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["infer", tmp.join("safe.rs").to_str().unwrap()])
        .output()
        .expect("failed to run assura infer on no-risk rust");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let combined = format!("{stdout}{stderr}");
    assert_eq!(
        out.status.code(),
        Some(0),
        "vacuous infer should exit 0: stdout={stdout} stderr={stderr}"
    );
    assert!(
        combined.contains("hint: pass -o contracts.assura to write bind skeletons"),
        "no-risk infer must hint at -o: {combined}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Unknown `--function` on a .rs file must exit 1 with the same not-found
/// envelope as the legacy non-.rs path.
#[test]
fn infer_rust_function_unknown_exits() {
    let tmp = unique_temp("assura_infer_fn_unknown");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("two.rs"),
        r#"
fn divide(a: i64, b: i64) -> i64 { a / b }
fn get(items: &[i32], idx: usize) -> i32 { items[idx] }
"#,
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args([
            "infer",
            "--json",
            "--function",
            "missing",
            tmp.join("two.rs").to_str().unwrap(),
        ])
        .output()
        .expect("failed to run assura infer --function missing");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(1),
        "unknown --function must exit 1: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("infer --json unknown function must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["success"], false, "{v}");
    let message = v["message"].as_str().unwrap_or("");
    assert!(
        message.contains("Function 'missing' not found"),
        "expected not-found message, got {v}"
    );
    let empty: Vec<serde_json::Value> = Vec::new();
    let available = v["available"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .filter_map(|n| n.as_str())
        .collect::<Vec<_>>();
    assert!(
        available.iter().any(|n| *n == "divide") && available.iter().any(|n| *n == "get"),
        "available must list divide and get, got {v}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `infer --json -o` on a rust file with a public function must include
/// `success: true` so agents can branch without checking `status`.
#[test]
fn infer_json_minus_o_reports_success() {
    let tmp = unique_temp("assura_infer_json_minus_o");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("safe.rs"),
        "pub fn add(a: i64, b: i64) -> i64 { a + b }\n",
    )
    .unwrap();
    let out_path = tmp.join("contracts.assura");

    let out = Command::new(assura_bin())
        .args([
            "infer",
            "--json",
            "-o",
            out_path.to_str().unwrap(),
            tmp.join("safe.rs").to_str().unwrap(),
        ])
        .output()
        .expect("failed to run assura infer --json -o");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "infer --json -o should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("infer --json -o must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(
        v["success"], true,
        "write-ok infer -o JSON must include success=true: {v}"
    );
    assert_eq!(v["status"], "ok", "status: ok stays as additive alias: {v}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Risk-pattern `infer --json -o` (suggestions written) must also set success.
#[test]
fn infer_json_minus_o_risk_pattern_reports_success() {
    let tmp = unique_temp("assura_infer_json_minus_o_risk");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("div.rs"),
        "pub fn divide(a: i64, b: i64) -> i64 { a / b }\n",
    )
    .unwrap();
    let out_path = tmp.join("contracts.assura");

    let out = Command::new(assura_bin())
        .args([
            "infer",
            "--json",
            "-o",
            out_path.to_str().unwrap(),
            tmp.join("div.rs").to_str().unwrap(),
        ])
        .output()
        .expect("failed to run assura infer --json -o on risk file");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "infer --json -o should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("infer --json -o must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(
        v["success"], true,
        "write-ok infer -o JSON must include success=true: {v}"
    );
    assert_eq!(v["status"], "ok", "status: ok stays as additive alias: {v}");
    let _ = std::fs::remove_dir_all(&tmp);
}

// =======================================================================
// IR sidecar pipeline: assura check loads {Name}.ir from disk
// =======================================================================

#[test]
fn check_loads_ir_sidecar_and_verifies_ensures() {
    let tmp = unique_temp("assura_ir_e2e");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let assura_path = tmp.join("CopyBytes.assura");
    std::fs::write(
        &assura_path,
        r#"
contract CopyBytes {
  input(raw: Bytes)
  output(result: Bytes)
  requires { raw.length() > 0 }
  ensures  { result.length() <= raw.length() }
}
"#,
    )
    .unwrap();
    std::fs::write(
        tmp.join("CopyBytes.ir"),
        r#"
module copy {
  fn #0 : ($0: Bytes) -> Bytes ! pure
  {
    $result = load $0 : Bytes
  }
}
"#,
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .arg("check")
        .arg(assura_path.to_str().unwrap())
        .current_dir(&tmp)
        .output()
        .expect("failed to run assura check");

    assert!(
        out.status.success(),
        "check should succeed with IR sidecar: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("verified") || combined.contains("Verified"),
        "expected verified ensures, got: {combined}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn ir_branch_sidecar_changes_verification_outcome() {
    let tmp = unique_temp("assura_ir_branch");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let assura_path = tmp.join("BranchMax.assura");
    std::fs::write(
        &assura_path,
        r#"
contract BranchMax {
  input(x: Int)
  output(result: Int)
  requires { x >= 0 }
  ensures  { result >= 0 }
}
"#,
    )
    .unwrap();
    std::fs::write(
        tmp.join("BranchMax.ir"),
        r#"
module branch {
  fn #0 : ($0: Int) -> Int ! pure
  {
    $1 = if $0 then #1 else #2 : Int
    $result = load $1 : Int
  }
  fn #1 : ($0: Int) -> Int ! pure
  {
    $result = load $0 : Int
  }
  fn #2 : ($0: Int) -> Int ! pure
  {
    $result = const 0 : Int
  }
}
"#,
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .arg("check")
        .arg(assura_path.to_str().unwrap())
        .current_dir(&tmp)
        .output()
        .expect("failed to run assura check");

    assert!(
        out.status.success(),
        "check with branch IR sidecar should verify ensures: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("verified") || combined.contains("Verified"),
        "expected verified ensures with branch IR, got: {combined}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn ir_branch_sidecar_broken_else_yields_counterexample() {
    let tmp = unique_temp("assura_ir_branch_neg");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let assura_path = tmp.join("BranchMax.assura");
    std::fs::write(
        &assura_path,
        r#"
contract BranchMax {
  input(x: Int)
  output(result: Int)
  requires { x >= 0 }
  ensures  { result >= 0 }
}
"#,
    )
    .unwrap();
    // Broken #2 body: sets result to -1, violating ensures { result >= 0 }
    std::fs::write(
        tmp.join("BranchMax.ir"),
        r#"
module branch {
  fn #0 : ($0: Int) -> Int ! pure
  {
    $1 = if $0 then #1 else #2 : Int
    $result = load $1 : Int
  }
  fn #1 : ($0: Int) -> Int ! pure
  {
    $result = load $0 : Int
  }
  fn #2 : ($0: Int) -> Int ! pure
  {
    $result = const -1 : Int
  }
}
"#,
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .arg("check")
        .arg(assura_path.to_str().unwrap())
        .current_dir(&tmp)
        .output()
        .expect("failed to run assura check");

    assert!(
        !out.status.success(),
        "check with broken branch IR should fail: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        combined.contains("counterexample") || combined.contains("Counterexample"),
        "expected counterexample from broken else branch, got: {combined}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn build_does_not_write_identity_stub_ir_for_unanalyzable_ensures() {
    let tmp = unique_temp("assura_ir_build");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // Square-root style ensures stay unanalyzable (result on both sides of *).
    // Inequality witnesses like result >= 0 are synthesizable on purpose.
    let assura_path = tmp.join("StubContract.assura");
    std::fs::write(
        &assura_path,
        r#"
contract StubContract {
  input(x: Int)
  output(result: Int)
  requires { x >= 0 }
  ensures  { result * result == x }
}
"#,
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["build", assura_path.to_str().unwrap()])
        .current_dir(&tmp)
        .output()
        .expect("failed to run assura build");

    assert!(
        out.status.success(),
        "build should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Identity "Stub IR" must not be persisted (would poison co-located load/codegen).
    let ir_path = tmp.join("generated/StubContract.ir");
    assert!(
        !ir_path.exists(),
        "build must not write identity stub IR for unanalyzable ensures"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn build_write_ir_writes_analyzable_colocated_sidecar() {
    let tmp = unique_temp("assura_write_ir_ok");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let assura_path = tmp.join("Echo.assura");
    std::fs::write(
        &assura_path,
        r#"
contract Echo {
  input(x: Int)
  output(result: Int)
  ensures { result == x }
}
"#,
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args([
            "build",
            assura_path.to_str().unwrap(),
            "--write-ir",
            "--output",
            tmp.join("out").to_str().unwrap(),
        ])
        .current_dir(&tmp)
        .output()
        .expect("failed to run assura build --write-ir");

    assert!(
        out.status.success(),
        "build --write-ir should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ir_path = tmp.join("Echo.ir");
    assert!(
        ir_path.exists(),
        "analyzable ensures should get co-located Echo.ir"
    );
    let ir_text = std::fs::read_to_string(&ir_path).unwrap();
    assert!(!ir_text.contains("Stub IR"), "must not be a labeled stub");
    assert!(
        ir_text.contains("load $0") || ir_text.contains("$result"),
        "expected identity-style body, got: {ir_text}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

// =======================================================================
// Build command: additional edge-case tests
// =======================================================================

#[test]
fn build_no_check_shows_check_skipped() {
    let tmp = unique_temp("assura_build_nocheck");
    let _ = std::fs::remove_dir_all(&tmp);
    let out = Command::new(assura_bin())
        .args([
            "build",
            "demos/libwebp-huffman.assura",
            "--output",
            tmp.to_str().unwrap(),
            "--no-check",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura build --no-check");
    assert!(
        out.status.success(),
        "build --no-check should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("check skipped"),
        "should mention 'check skipped' in stdout: {stdout}"
    );
    // Files should still be generated
    assert!(
        tmp.join("Cargo.toml").exists(),
        "Cargo.toml should still be generated with --no-check"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn build_with_type_errors_fails() {
    let tmp = unique_temp("assura_build_type_err");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("bad.assura");
    // requires clause body is a String, not Bool => type error
    std::fs::write(
        &src,
        r#"
contract Bad {
  input(x: Int)
  output(result: Int)
  requires { "not a bool" }
  ensures { result >= 0 }
}
"#,
    )
    .unwrap();

    let out_dir = tmp.join("out");
    let out = Command::new(assura_bin())
        .args([
            "build",
            src.to_str().unwrap(),
            "--output",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .expect("failed to run assura build with type errors");
    assert!(
        !out.status.success(),
        "build should fail on type-error source"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("error") || stderr.contains("Error"),
        "stderr should mention error: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn build_generates_debug_assert_for_requires() {
    let tmp = unique_temp("assura_build_debug_assert");
    let _ = std::fs::remove_dir_all(&tmp);
    let out = Command::new(assura_bin())
        .args([
            "build",
            "demos/libwebp-huffman.assura",
            "--output",
            tmp.to_str().unwrap(),
            "--no-check",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura build");
    assert!(
        out.status.success(),
        "build should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // The generated lib.rs should contain debug_assert! from requires clauses
    let lib_path = tmp.join("src/lib.rs");
    assert!(lib_path.exists(), "src/lib.rs should exist");
    let lib_content = std::fs::read_to_string(&lib_path).unwrap();
    assert!(
        lib_content.contains("debug_assert!"),
        "generated Rust should contain debug_assert! from requires clauses"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn build_solver_flag_z3_accepted() {
    let tmp = unique_temp("assura_build_solver_z3");
    let _ = std::fs::remove_dir_all(&tmp);
    let out = Command::new(assura_bin())
        .args([
            "build",
            "demos/libwebp-huffman.assura",
            "--output",
            tmp.to_str().unwrap(),
            "--solver",
            "z3",
            "--no-check",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura build --solver z3");
    assert!(
        out.status.success(),
        "build --solver z3 should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        tmp.join("Cargo.toml").exists(),
        "Cargo.toml should exist after build with --solver z3"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn build_multiple_demos_succeed() {
    // Verify that several demo files all build successfully.
    let demos = [
        "demos/zlib-inflate.assura",
        "demos/taint-tracking.assura",
        "demos/heartbleed.assura",
    ];
    for demo in &demos {
        let tmp = unique_temp(&format!(
            "assura_build_multi_{}",
            demo.replace(['/', '.'], "_")
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let out = Command::new(assura_bin())
            .args([
                "build",
                demo,
                "--output",
                tmp.to_str().unwrap(),
                "--no-check",
            ])
            .current_dir(workspace_root())
            .output()
            .unwrap_or_else(|e| panic!("failed to run assura build {demo}: {e}"));
        assert!(
            out.status.success(),
            "build {demo} should succeed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            tmp.join("Cargo.toml").exists(),
            "Cargo.toml should exist for {demo}"
        );
        assert!(
            tmp.join("src/lib.rs").exists(),
            "src/lib.rs should exist for {demo}"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

// =======================================================================
// Init / Check / Build workflow integration tests
// =======================================================================

#[test]
fn init_creates_project_structure() {
    let tmp = unique_temp("assura_init_structure");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let out = Command::new(assura_bin())
        .args(["init", "test-project"])
        .current_dir(&tmp)
        .output()
        .expect("failed to run assura init");
    assert!(
        out.status.success(),
        "init should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let project = tmp.join("test-project");
    assert!(
        project.join("assura.toml").exists(),
        "assura.toml should exist"
    );
    assert!(
        project.join("contracts/lib.assura").exists(),
        "contracts/lib.assura should exist"
    );

    let toml_content = std::fs::read_to_string(project.join("assura.toml")).unwrap();
    assert!(
        toml_content.contains("[package]"),
        "assura.toml should contain [package]: {toml_content}"
    );
    assert!(
        toml_content.contains("2=quantified/termination") && toml_content.contains("3=BMC"),
        "assura.toml layer comment should name layers 0 through 3: {toml_content}"
    );

    let lib_content = std::fs::read_to_string(project.join("contracts/lib.assura")).unwrap();
    assert!(
        lib_content.contains("SafeDivision"),
        "lib.assura should contain SafeDivision: {lib_content}"
    );
    assert!(
        lib_content.contains("result == a / b"),
        "template ensures should mention result (not vacuous requires copy): {lib_content}"
    );
    assert!(
        project.join("contracts/SafeDivision.ir").exists(),
        "co-located SafeDivision.ir should exist for result ensures"
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("cd test-project") && stdout.contains("assura check contracts/lib.assura"),
        "init should print the first check command: {stdout}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn init_fails_on_existing_directory() {
    let tmp = unique_temp("assura_init_existing");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // Pre-create the project directory so init should fail
    std::fs::create_dir_all(tmp.join("test-project")).unwrap();

    let out = Command::new(assura_bin())
        .args(["init", "test-project"])
        .current_dir(&tmp)
        .output()
        .expect("failed to run assura init");
    assert!(
        !out.status.success(),
        "init should fail when directory already exists"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("already exists"),
        "stderr should mention directory already exists: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn init_rejects_empty_and_invalid_names() {
    let tmp = unique_temp("assura_init_invalid_names");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    for bad in ["", "bad name", "1lead", "a/b", ".", ".."] {
        let out = Command::new(assura_bin())
            .args(["init", bad])
            .current_dir(&tmp)
            .output()
            .expect("failed to run assura init");
        assert_eq!(
            out.status.code(),
            Some(2),
            "init {bad:?} should exit 2: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        // Empty name must not write into the working directory.
        assert!(
            !tmp.join("assura.toml").exists(),
            "init {bad:?} must not create assura.toml in cwd"
        );
        assert!(
            !tmp.join("contracts").exists(),
            "init {bad:?} must not create contracts/ in cwd"
        );
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn check_rejects_invalid_layer() {
    let tmp = unique_temp("assura_layer_invalid");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("ok.assura");
    std::fs::write(
        &src,
        "contract T { input(x: Int) requires { x >= 0 } ensures { x >= 0 } }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check", src.to_str().unwrap(), "--layer", "99"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check --layer 99");
    assert_eq!(
        out.status.code(),
        Some(2),
        "invalid layer should exit 2: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("invalid --layer") || stderr.contains("expected 0"),
        "stderr should explain layer range: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

/// 255 is outside 0..=3. Help must not print it as the default, and
/// passing it must exit 2. Omitting the flag still checks.
#[test]
fn check_rejects_layer_255_and_help_omits_sentinel() {
    let help = Command::new(assura_bin())
        .args(["check", "--help"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check --help");
    let help_out = String::from_utf8_lossy(&help.stdout);
    assert!(
        help.status.success(),
        "check --help failed: {help_out} {}",
        String::from_utf8_lossy(&help.stderr)
    );
    assert!(
        help_out.contains("--layer"),
        "check --help must document --layer:\n{help_out}"
    );
    assert!(
        !help_out.contains("[default: 255]"),
        "check --help must not advertise 255 as the --layer default:\n{help_out}"
    );

    let tmp = unique_temp("assura_layer_255");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("ok.assura");
    std::fs::write(
        &src,
        "contract T { input(x: Int) requires { x >= 0 } ensures { x >= 0 } }\n",
    )
    .unwrap();

    let omitted = Command::new(assura_bin())
        .args(["check", src.to_str().unwrap()])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check with layer omitted");
    assert!(
        omitted.status.success(),
        "omitted --layer should still check: {}",
        String::from_utf8_lossy(&omitted.stderr)
    );

    let out = Command::new(assura_bin())
        .args(["check", src.to_str().unwrap(), "--layer", "255"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check --layer 255");
    assert_eq!(
        out.status.code(),
        Some(2),
        "layer 255 should exit 2: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("invalid --layer"),
        "stderr should reject layer 255: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn init_then_check_contracts() {
    let tmp = unique_temp("assura_init_check");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // Step 1: init
    let init_out = Command::new(assura_bin())
        .args(["init", "test-project"])
        .current_dir(&tmp)
        .output()
        .expect("failed to run assura init");
    assert!(
        init_out.status.success(),
        "init should succeed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );

    // Step 2: check the generated contract file
    let contract = tmp.join("test-project/contracts/lib.assura");
    let check_out = Command::new(assura_bin())
        .args(["check", contract.to_str().unwrap()])
        .output()
        .expect("failed to run assura check on init'd contract");
    assert!(
        check_out.status.success(),
        "check on init'd contract should succeed: {}",
        String::from_utf8_lossy(&check_out.stderr)
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn check_project_directory_mode() {
    let tmp = unique_temp("assura_check_project");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("contracts")).unwrap();

    // Create assura.toml
    std::fs::write(
        tmp.join("assura.toml"),
        "[package]\nname = \"test\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();

    // Create a valid contract
    std::fs::write(
        tmp.join("contracts/lib.assura"),
        "contract Simple {\n    input(x: Int)\n    output(result: Int)\n    requires { x >= 0 }\n    ensures { x >= 0 }\n}\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check", tmp.to_str().unwrap()])
        .output()
        .expect("failed to run assura check on project directory");
    assert!(
        out.status.success(),
        "check on project directory should succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn init_then_build_generates_rust() {
    let tmp = unique_temp("assura_init_build");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // Step 1: init
    let init_out = Command::new(assura_bin())
        .args(["init", "test-project"])
        .current_dir(&tmp)
        .output()
        .expect("failed to run assura init");
    assert!(
        init_out.status.success(),
        "init should succeed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );

    // Step 2: build the generated contract
    let contract = tmp.join("test-project/contracts/lib.assura");
    let gen_dir = tmp.join("generated");
    let build_out = Command::new(assura_bin())
        .args([
            "build",
            contract.to_str().unwrap(),
            "--output",
            gen_dir.to_str().unwrap(),
        ])
        .output()
        .expect("failed to run assura build on init'd contract");
    assert!(
        build_out.status.success(),
        "build on init'd contract should succeed: {}",
        String::from_utf8_lossy(&build_out.stderr)
    );
    assert!(
        gen_dir.join("Cargo.toml").exists(),
        "generated/Cargo.toml should exist"
    );
    assert!(
        gen_dir.join("src/lib.rs").exists(),
        "generated/src/lib.rs should exist"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

// =======================================================================
// #679: Build produces compiled artifact (not just codegen)
// =======================================================================

#[test]
fn build_produces_native_artifact() {
    let tmp = unique_temp("assura_build_artifact");
    let _ = std::fs::remove_dir_all(&tmp);
    // Run without --no-check so cargo build actually runs
    let out = Command::new(assura_bin())
        .args([
            "build",
            "demos/libwebp-huffman.assura",
            "--output",
            tmp.to_str().unwrap(),
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura build");
    assert!(
        out.status.success(),
        "build should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Cargo 1.100 uplifts the library to target/debug/lib<name>.rlib.
    // Older Cargo kept rlibs under target/debug/deps/.
    let profile_dir = tmp.join("target/debug");
    let has_rlib = [profile_dir.clone(), profile_dir.join("deps")]
        .into_iter()
        .filter(|dir| dir.is_dir())
        .any(|dir| {
            std::fs::read_dir(&dir)
                .expect("should be able to read build dir")
                .flatten()
                .any(|e| {
                    let path = e.path();
                    path.is_file()
                        && path
                            .extension()
                            .is_some_and(|ext| ext == "rlib" || ext == "rmeta")
                })
        });
    assert!(
        has_rlib,
        "should produce an rlib or rmeta in {} or its deps/",
        profile_dir.display()
    );

    // CLI output should mention the artifact path and size
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("OK  ")
            && stdout.contains("bytes")
            && (stdout.contains(".rlib") || stdout.contains(".rmeta")),
        "stdout should report OK, artifact path, and size: {stdout}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn build_output_includes_artifact_size() {
    let tmp = unique_temp("assura_build_artifact_size");
    let _ = std::fs::remove_dir_all(&tmp);
    let out = Command::new(assura_bin())
        .args([
            "build",
            "demos/heartbleed.assura",
            "--output",
            tmp.to_str().unwrap(),
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura build");
    assert!(
        out.status.success(),
        "build should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let stdout = String::from_utf8_lossy(&out.stdout);
    // The output should report the artifact with a byte count (e.g. "1234 bytes")
    // or at minimum the OK status line
    assert!(
        stdout.contains("OK  ") && stdout.contains("bytes"),
        "stdout should contain OK status line with byte size: {stdout}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

// =======================================================================
// CLI subcommand smoke tests (fmt, doc, test-gen, agent-instructions, doctor)
// =======================================================================

#[test]
fn fmt_formats_valid_file() {
    let tmp = unique_temp("assura_fmt_ok");
    let file = tmp.join("test.assura");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::copy(
        format!("{}/demos/libwebp-huffman.assura", workspace_root()),
        &file,
    )
    .unwrap();
    // Format in-place first
    let out = Command::new(assura_bin())
        .args(["fmt", file.to_str().unwrap()])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura fmt");
    assert!(
        out.status.success(),
        "fmt should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // --check on the already-formatted file should succeed
    let out2 = Command::new(assura_bin())
        .args(["fmt", file.to_str().unwrap(), "--check"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura fmt --check");
    assert!(
        out2.status.success(),
        "fmt --check should succeed on already-formatted file: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn fmt_rejects_unparseable_input() {
    let tmp = unique_temp("assura_fmt_bad");
    let bad_file = tmp.join("bad.assura");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(&bad_file, "@@@ not valid syntax").unwrap();
    let out = Command::new(assura_bin())
        .args(["fmt", bad_file.to_str().unwrap(), "--check"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura fmt");
    assert!(
        !out.status.success(),
        "fmt --check should fail on unparseable input"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("parse error"),
        "stderr should mention parse error: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn doc_generates_markdown_for_demo() {
    let tmp = unique_temp("assura_doc_output");
    let _ = std::fs::remove_dir_all(&tmp);
    let out = Command::new(assura_bin())
        .args([
            "doc",
            "demos/libwebp-huffman.assura",
            "--output",
            tmp.to_str().unwrap(),
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura doc");
    assert!(
        out.status.success(),
        "doc should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Should have created at least one .md file in the output dir
    let has_md = tmp.exists()
        && std::fs::read_dir(&tmp)
            .map(|entries| {
                entries
                    .flatten()
                    .any(|e| e.path().extension().is_some_and(|x| x == "md"))
            })
            .unwrap_or(false);
    assert!(has_md, "doc should produce .md files in output dir");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_gen_produces_output_for_demo() {
    let out = Command::new(assura_bin())
        .args(["test-gen", "demos/heartbleed.assura"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura test-gen");
    assert!(
        out.status.success(),
        "test-gen should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    // Generated tests should contain Rust test markers
    assert!(
        stdout.contains("#[test]") && stdout.contains("fn "),
        "test-gen should produce Rust test code: {stdout}"
    );
}

#[test]
fn agent_instructions_prints_reference() {
    let out = Command::new(assura_bin())
        .args(["agent-instructions"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura agent-instructions");
    assert!(
        out.status.success(),
        "agent-instructions should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    // Should contain the type mapping table and basic reference info
    assert!(
        stdout.contains("Int") && stdout.contains("Bool"),
        "agent-instructions should print type mappings: {stdout}"
    );
}

#[test]
fn doctor_checks_installation() {
    let out = Command::new(assura_bin())
        .args(["doctor"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura doctor");
    // doctor should succeed (rustc and cargo are available in test env)
    assert!(
        out.status.success(),
        "doctor should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Assura Doctor"),
        "doctor should print header: {stdout}"
    );
    assert!(
        stdout.contains("rustc:") && stdout.contains("cargo:"),
        "doctor should check rustc and cargo: {stdout}"
    );
}

// =======================================================================
// fixrealloop: stdin (`-`) for assura check
// =======================================================================

#[test]
fn check_reads_source_from_stdin_dash() {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new(assura_bin())
        .args(["check", "-", "--json"])
        .current_dir(workspace_root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn assura check -");

    {
        let stdin = child.stdin.as_mut().expect("stdin");
        stdin
            .write_all(
                b"contract T {\n  input(x: Int)\n  requires { x >= 0 }\n  ensures { x >= 0 }\n}\n",
            )
            .expect("write stdin");
    }

    let out = child.wait_with_output().expect("wait");
    assert!(
        out.status.success(),
        "check - should succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.trim_start().starts_with('{'),
        "JSON output expected: {stdout}"
    );
    assert!(
        stdout.contains("<stdin>") || stdout.contains("\"success\""),
        "stdin check should produce file_info: {stdout}"
    );
}

#[test]
fn check_watch_rejects_stdin() {
    let out = Command::new(assura_bin())
        .args(["check", "-", "--watch"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura check - --watch");
    assert_eq!(
        out.status.code(),
        Some(2),
        "watch+stdin should exit 2: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("stdin") || stderr.contains("watch"),
        "error should mention watch/stdin: {stderr}"
    );
}

#[test]
fn check_watch_rejects_stdin_json() {
    let out = Command::new(assura_bin())
        .args(["check", "-", "--watch", "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run assura check - --watch --json");
    assert_eq!(
        out.status.code(),
        Some(2),
        "watch+stdin --json should exit 2: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value =
        serde_json::from_str(&stdout).expect("watch+stdin --json must be JSON");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"], "watch_stdin_unsupported");
}

/// test-gen -o write failure under --json must be parseable.
#[test]
fn test_gen_write_fail_json() {
    let tmp = unique_temp("assura_test_gen_write");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("c.assura"),
        "contract C { requires { true } ensures { true } fn f(x: Int) -> Int }\n",
    )
    .unwrap();
    // Parent is a file so mkdir fails on Windows and Unix.
    let blocker = tmp.join("not_a_dir");
    std::fs::write(&blocker, b"x").unwrap();
    let bad_out = blocker.join("out.rs");
    let out = Command::new(assura_bin())
        .args([
            "test-gen",
            tmp.join("c.assura").to_str().unwrap(),
            "-o",
            bad_out.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("failed to run test-gen -o --json");
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value =
        serde_json::from_str(&stdout).expect("test-gen write fail --json must be JSON");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"], "write_failed");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// #977: clap missing required args under global --json must be JSON.
#[test]
fn clap_missing_arg_json() {
    let out = Command::new(assura_bin())
        .args(["fmt", "--json"])
        .output()
        .expect("failed to run fmt --json without file");
    assert_eq!(
        out.status.code(),
        Some(2),
        "missing required arg should exit 2: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value =
        serde_json::from_str(&stdout).expect("clap missing arg under --json must be JSON");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"], "cli_error");
    assert!(
        v["kind"].as_str().unwrap_or("").contains("Missing")
            || v["message"].as_str().unwrap_or("").contains("required"),
        "expected missing-arg kind/message, got {v}"
    );
}

/// `assura --json mcp` with closed stdin must emit JSON on stdout (not bare stderr).
#[test]
fn mcp_json_error_on_closed_stdin_is_parseable() {
    use std::process::Stdio;

    let out = Command::new(assura_bin())
        .args(["--json", "mcp"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("failed to run assura --json mcp");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "mcp with null stdin should fail");
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("mcp --json must be JSON on stdout: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"].as_str().is_some() || v["message"].as_str().is_some(),
        "need error/message fields: {v}"
    );
    assert!(
        !stderr.contains("MCP server error:"),
        "human MCP error must not leak under --json: {stderr}"
    );
}

/// Global `--json` with invalid `--format` must emit JSON (coverage/audit/diff).
#[test]
fn coverage_invalid_format_json() {
    let out = Command::new(assura_bin())
        .args(["coverage", ".", "--format", "xml", "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run coverage --format xml --json");
    assert_eq!(out.status.code(), Some(2));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value =
        serde_json::from_str(&stdout).expect("invalid --format under --json must be JSON");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"], "invalid_format");
    assert_eq!(v["format"], "xml");
}

/// `check --watch --json` on a missing path must emit JSON, not bare stderr.
#[test]
fn check_watch_missing_path_json() {
    let out = Command::new(assura_bin())
        .args(["check", "/no/such/watch/path.assura", "--watch", "--json"])
        .output()
        .expect("failed to run assura check --watch --json");
    assert_eq!(
        out.status.code(),
        Some(2),
        "missing path should exit 2: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value =
        serde_json::from_str(&stdout).expect("watch missing path --json must be JSON");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"], "cannot_resolve_path");
    assert_eq!(v["watch"], true);
}

/// `check --json` on a missing file must use the same report envelope as a
/// normal check (object with `diagnostics` / `file_info`), not a bare array.
#[test]
fn check_missing_file_json_envelope() {
    let out = Command::new(assura_bin())
        .args(["check", "/no/such/check/path.assura", "--json"])
        .output()
        .expect("failed to run assura check --json missing");
    assert_eq!(
        out.status.code(),
        Some(2),
        "missing path should exit 2: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value =
        serde_json::from_str(&stdout).expect("missing path --json must be a JSON object");
    assert!(v.is_object(), "expected object envelope, got: {stdout}");
    assert_eq!(v["file_info"]["success"], false);
    assert_eq!(v["file_info"]["file"], "/no/such/check/path.assura");
    let diags = v["diagnostics"].as_array().expect("diagnostics array");
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0]["code"], "A01000");
    assert!(v["verification"].is_array());
}

/// `check --json` on a directory with no `.assura` files uses the project
/// report object and exits 2. A bare diagnostic array is not that report.
#[test]
fn check_empty_dir_json_uses_project_envelope() {
    let tmp = unique_temp("assura_check_empty_dir");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let out = Command::new(assura_bin())
        .args(["check", tmp.to_str().unwrap(), "--json"])
        .output()
        .expect("failed to run assura check --json on empty dir");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(2),
        "empty dir should exit 2: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value =
        serde_json::from_str(stdout.trim()).expect("empty dir --json must be a JSON object");
    assert!(v.is_object(), "expected project envelope, got: {stdout}");
    assert_eq!(v["success"], false);
    assert_eq!(v["modules"], 0);
    assert_eq!(v["errors"], 1);
    let diags = v["diagnostics"].as_array().expect("diagnostics array");
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0]["code"], "A02010");

    let _ = std::fs::remove_dir_all(&tmp);
}

/// Empty `.assura` check --json keeps `file_info.vacuous` and also emits
/// top-level `vacuous` / `vacuous_reason` / `success` (MCP-aligned).
#[test]
fn check_empty_file_json_has_top_level_vacuous() {
    let tmp = unique_temp("assura_check_empty_vacuous");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("empty.assura");
    std::fs::write(&path, "// empty\n").unwrap();

    let out = Command::new(assura_bin())
        .args(["check", "--json", path.to_str().unwrap()])
        .output()
        .expect("failed to run assura check --json on empty file");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "empty check should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check --json empty must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(
        v["file_info"]["vacuous"], true,
        "legacy file_info.vacuous must remain: {v}"
    );
    assert_eq!(v["vacuous"], true, "top-level vacuous required: {v}");
    assert_eq!(v["success"], true, "top-level success required: {v}");
    let reason = v["vacuous_reason"].as_str().unwrap_or("");
    assert!(!reason.is_empty(), "top-level vacuous_reason required: {v}");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn check_all_vacuous_clauses_set_top_level_vacuous() {
    let tmp = unique_temp("assura_check_nat_wrap_vacuous");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("nat.assura");
    std::fs::write(
        &path,
        "contract NatSum {\n  input(a: Nat, b: Nat)\n  ensures { a + b <= 18446744073709551615 }\n}\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check", "--json", path.to_str().unwrap()])
        .output()
        .expect("failed to run assura check --json on nat wrap");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "nat wrap check should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check --json nat wrap must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["success"], true, "{v}");
    assert_eq!(
        v["vacuous"], true,
        "top-level vacuous must match the clause: {v}"
    );
    assert_eq!(v["file_info"]["vacuous"], true, "{v}");
    let reason = v["vacuous_reason"].as_str().unwrap_or("");
    assert!(
        reason.contains("wrap"),
        "top-level vacuous_reason must name the Nat wrap: {v}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn check_unclosed_contract_does_not_verify() {
    let tmp = unique_temp("assura_check_unclosed");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("bad.assura");
    std::fs::write(&path, "contract Bad {\n  ensures { x > 0 }\n").unwrap();

    let out = Command::new(assura_bin())
        .args(["check", path.to_str().unwrap()])
        .output()
        .expect("failed to run assura check on unclosed contract");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let combined = format!("{stdout}{stderr}");
    assert_eq!(
        out.status.code(),
        Some(1),
        "unclosed contract should exit 1: {combined}"
    );
    assert!(
        combined.contains("A01002"),
        "expected a syntax error: {combined}"
    );
    assert!(
        !combined.contains("A05100"),
        "syntax errors must not also produce a counterexample: {combined}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn check_unresolved_import_does_not_verify_unknown_name() {
    let tmp = unique_temp("assura_check_unresolved_import_name");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("missing.assura");
    std::fs::write(
        &path,
        "import missing.mod\ncontract Missing {\n  input(x: Int)\n  ensures { y == y }\n}\n",
    )
    .unwrap();
    let out = Command::new(assura_bin())
        .args(["check", "--json", path.to_str().unwrap()])
        .output()
        .expect("failed to run assura check");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(1),
        "unknown y must not pass: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["success"], false, "{v}");
    assert!(
        v["verification"].as_array().is_some_and(|a| a.is_empty()),
        "must not verify y == y behind a missing import: {v}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn check_undefined_clause_name_is_not_verified() {
    let tmp = unique_temp("assura_check_undefined_name");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("missing.assura");
    std::fs::write(
        &path,
        "contract Missing {\n  input(x: Int)\n  ensures { y == y }\n}\n",
    )
    .unwrap();
    let out = Command::new(assura_bin())
        .args(["check", "--json", path.to_str().unwrap()])
        .output()
        .expect("failed to run assura check");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(1),
        "undefined y must not pass: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["success"], false, "{v}");
    assert_eq!(v["vacuous"], false, "{v}");
    let diags = v["diagnostics"].as_array().expect("diagnostics");
    assert!(
        diags
            .iter()
            .any(|d| d["code"] == "A02001" && d["severity"] == "error"),
        "{v}"
    );
    assert!(
        v["verification"].as_array().is_some_and(|a| a.is_empty()),
        "must not verify a clause that names an undefined variable: {v}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn check_layer_zero_json_does_not_look_like_a_proof() {
    let tmp = unique_temp("assura_check_layer0");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("false.assura");
    std::fs::write(
        &path,
        "contract Impossible {\n  input(x: Int)\n  requires { x >= 0 }\n  ensures { false }\n}\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check", "--layer", "0", "--json", path.to_str().unwrap()])
        .output()
        .expect("failed to run assura check --layer 0");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "layer 0 is structural only: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("layer 0 --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["success"], true, "{v}");
    assert_eq!(v["vacuous"], true, "layer 0 must not look proved: {v}");
    let reason = v["vacuous_reason"].as_str().unwrap_or("");
    assert!(
        reason.contains("layer 0"),
        "reason should say verification was skipped: {v}"
    );
    assert!(
        v["verification"].as_array().is_some_and(|a| a.is_empty()),
        "{v}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn check_rust_file_with_no_clauses_is_vacuous() {
    let tmp = unique_temp("assura_check_rust_fn");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("lib.rs");
    std::fs::write(&path, "fn f() {}\n").unwrap();

    let out = Command::new(assura_bin())
        .args(["check", "--json", path.to_str().unwrap()])
        .output()
        .expect("failed to run assura check on a bare function");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "bare function should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check --json bare function must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["success"], true, "{v}");
    assert_eq!(
        v["vacuous"], true,
        "a function with no clauses is not a proof: {v}"
    );
    let reason = v["vacuous_reason"].as_str().unwrap_or("");
    assert!(
        reason.contains("no verifiable clauses"),
        "reason should say nothing was proved: {v}"
    );

    let human = Command::new(assura_bin())
        .args(["check", path.to_str().unwrap()])
        .output()
        .expect("failed to run human check");
    let human_text = format!(
        "{}{}",
        String::from_utf8_lossy(&human.stdout),
        String::from_utf8_lossy(&human.stderr)
    );
    assert!(
        human_text.contains("no verifiable clauses"),
        "human check must not say the Rust file was proved: {human_text}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn check_timeout_flag_is_accepted() {
    let out = Command::new(assura_bin())
        .args([
            "check",
            "/no/such/check/timeout.assura",
            "--json",
            "--timeout",
            "2000",
        ])
        .output()
        .expect("failed to run assura check --timeout");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("unexpected argument") && !stdout.contains("unexpected argument"),
        "SPEC documents check --timeout; clap must accept it: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value =
        serde_json::from_str(&stdout).expect("missing path --json must still be a JSON object");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(v["file_info"]["success"], false);
}

#[test]
fn check_showcase_only_filters_by_header() {
    let tmp = unique_temp("assura_showcase_only");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("showcase.assura"),
        "// SHOWCASE (must-pass)\ncontract A { input(x: Int) requires { x >= 0 } ensures { x >= 0 } }\n",
    )
    .unwrap();
    std::fs::write(
        tmp.join("other.assura"),
        "contract B { input(x: Int) requires { x >= 0 } ensures { x >= 0 } }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check", tmp.to_str().unwrap(), "--showcase-only"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run showcase-only check");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let combined = format!("{stdout}{stderr}");
    assert!(
        out.status.success(),
        "showcase-only should succeed: {combined}"
    );
    assert!(
        combined.contains("1 module") || combined.contains("modules\": 1"),
        "should check only the SHOWCASE file: {combined}"
    );
    assert!(
        !combined.contains("other") || combined.contains("showcase"),
        "should include showcase module: {combined}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// --showcase-only with zero matches is vacuous (not silent "all green").
#[test]
fn check_showcase_only_vacuous_when_none_match() {
    let tmp = unique_temp("assura_showcase_vacuous");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(
        tmp.join("plain.assura"),
        "contract C { requires { true } ensures { true } fn f(x: Int) -> Int }\n",
    )
    .unwrap();
    let out = Command::new(assura_bin())
        .args(["check", tmp.to_str().unwrap(), "--showcase-only", "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("showcase vacuous");
    assert!(out.status.success());
    let v: serde_json::Value =
        serde_json::from_str(&String::from_utf8_lossy(&out.stdout)).expect("json");
    assert_eq!(v["modules"], 0);
    assert_eq!(v["vacuous"], true);
    assert_eq!(v["success"], true);
    assert_eq!(v["showcase_only"], true);
    assert!(
        v["vacuous_reason"]
            .as_str()
            .unwrap_or("")
            .contains("SHOWCASE"),
        "{v}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn diff_global_json_flag_emits_json() {
    let tmp = unique_temp("assura_diff_global_json");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let a = tmp.join("a.assura");
    let b = tmp.join("b.assura");
    std::fs::write(
        &a,
        "contract T { input(x: Int) requires { x >= 0 } ensures { x >= 0 } }\n",
    )
    .unwrap();
    std::fs::write(
        &b,
        "contract T { input(x: Int) requires { x > 0 } ensures { x >= 0 } }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["diff", a.to_str().unwrap(), b.to_str().unwrap(), "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("diff --json");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.trim_start().starts_with('{'),
        "global --json should yield JSON, got: {stdout}"
    );
    assert!(
        stdout.contains("\"changes\"") || stdout.contains("identical"),
        "JSON should have changes/identical: {stdout}"
    );
    // Should not print human "Requires:" banner as sole format
    assert!(
        !stdout.starts_with("T:"),
        "must not be human-only format: {stdout}"
    );

    let id = Command::new(assura_bin())
        .args(["diff", a.to_str().unwrap(), a.to_str().unwrap(), "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("diff identical --json");
    let id_out = String::from_utf8_lossy(&id.stdout);
    assert!(
        id_out.trim_start().starts_with('{'),
        "identical diff --json should be JSON: {id_out}"
    );
    assert!(
        !id_out.contains("No structural differences"),
        "must not print human identical message: {id_out}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn project_check_fails_on_missing_import() {
    let tmp = unique_temp("assura_missing_import_proj");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("contracts")).unwrap();
    std::fs::write(
        tmp.join("assura.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        tmp.join("contracts/lib.assura"),
        "module lib;\ncontract C { requires { true } ensures { true } }\n",
    )
    .unwrap();
    std::fs::write(
        tmp.join("contracts/use.assura"),
        "module use_mod;\nimport missing_mod;\ncontract U { requires { true } ensures { true } }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check", tmp.to_str().unwrap()])
        .current_dir(workspace_root())
        .output()
        .expect("check project");
    assert!(
        !out.status.success(),
        "missing import must fail project check: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("missing_mod") || stderr.contains("resolution"),
        "stderr should mention missing import: {stderr}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn single_file_missing_import_is_a02010_not_unused() {
    let tmp = unique_temp("assura_missing_import_single");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("x.assura");
    std::fs::write(
        &path,
        "module m;\nimport missing_mod;\ncontract C { requires { true } ensures { true } }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check", path.to_str().unwrap(), "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("check single");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("A02010"), "expected A02010, got {stdout}");
    assert!(
        !stdout.contains("A02007"),
        "must not mislabel as unused import: {stdout}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn check_rejects_empty_requires_body() {
    let tmp = unique_temp("assura_empty_requires");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let path = tmp.join("e.assura");
    std::fs::write(
        &path,
        "contract E {\n  input(x: Int)\n  requires { }\n  ensures { true }\n}\n",
    )
    .unwrap();
    let out = Command::new(assura_bin())
        .args(["check", path.to_str().unwrap(), "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("check");
    assert!(!out.status.success(), "empty requires must fail");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("A03006"),
        "expected A03006 for empty requires: {stdout}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn diff_rejects_invalid_format() {
    let tmp = unique_temp("assura_diff_bad_format");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let a = tmp.join("a.assura");
    std::fs::write(
        &a,
        "contract T { input(x: Int) requires { x >= 0 } ensures { x >= 0 } }\n",
    )
    .unwrap();
    let out = Command::new(assura_bin())
        .args([
            "diff",
            a.to_str().unwrap(),
            a.to_str().unwrap(),
            "--format",
            "xml",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("diff");
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("invalid --format") || stderr.contains("expected human"),
        "stderr: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn explain_json_and_doctor_json() {
    let out = Command::new(assura_bin())
        .args(["explain", "A03001", "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("explain");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.trim_start().starts_with('{'), "json: {stdout}");
    assert!(stdout.contains("\"code\"") && stdout.contains("A03001"));

    let doc = Command::new(assura_bin())
        .args(["doctor", "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("doctor");
    // may fail if z3 missing in env; still expect JSON
    let dstdout = String::from_utf8_lossy(&doc.stdout);
    assert!(
        dstdout.trim_start().starts_with('{'),
        "doctor --json should emit JSON: {dstdout}"
    );
    assert!(dstdout.contains("\"checks\"") || dstdout.contains("assura"));
}

#[test]
fn fmt_accepts_directory() {
    let tmp = unique_temp("assura_fmt_dir");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("src")).unwrap();
    std::fs::write(
        tmp.join("src/a.assura"),
        "contract A{input(x:Int)requires{x>=0}ensures{x>=0}}\n",
    )
    .unwrap();
    std::fs::write(
        tmp.join("src/b.assura"),
        "contract B{input(y:Int)requires{y>0}ensures{y>0}}\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["fmt", tmp.to_str().unwrap()])
        .current_dir(workspace_root())
        .output()
        .expect("fmt dir");
    assert!(
        out.status.success(),
        "fmt dir should succeed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let a = std::fs::read_to_string(tmp.join("src/a.assura")).unwrap();
    assert!(
        a.contains('\n') && a.lines().count() > 1,
        "expected expanded a.assura: {a:?}"
    );

    let check = Command::new(assura_bin())
        .args(["fmt", tmp.to_str().unwrap(), "--check"])
        .current_dir(workspace_root())
        .output()
        .expect("fmt --check dir");
    assert!(
        check.status.success(),
        "fmt --check after fmt should pass: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

/// --dump-smt mkdir failure under --json must be parseable.
/// Parent is a file so mkdir fails on Windows and Unix (`/no/write/path`
/// is creatable on Windows).
#[test]
fn check_dump_smt_mkdir_fail_json() {
    let tmp = unique_temp("assura_dump_smt_mkdir");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let blocker = tmp.join("not_a_dir");
    std::fs::write(&blocker, b"x").unwrap();
    let bad_dir = blocker.join("smt");
    let out = Command::new(assura_bin())
        .args([
            "check",
            "demos/heartbleed.assura",
            "--dump-smt",
            bad_dir.to_str().unwrap(),
            "--json",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check --dump-smt --json");
    assert_eq!(out.status.code(), Some(2));
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value =
        serde_json::from_str(&stdout).expect("dump-smt mkdir fail --json must be JSON");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"], "dump_smt_mkdir_failed");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `ir --json -o` write failure (unwritable path) must emit JSON, not bare stderr.
#[test]
fn ir_json_write_fail_is_parseable() {
    let tmp = unique_temp("assura_ir_json_write");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ir_path = tmp.join("ok.ir");
    std::fs::write(
        &ir_path,
        r#"module M {
  fn #0 : ($0: Int) -> Int ! pure
  {
    $result = load $0 : Int
  }
}
"#,
    )
    .unwrap();
    // Parent is a file so mkdir fails on Windows and Unix.
    let blocker = tmp.join("not_a_dir");
    std::fs::write(&blocker, b"x").unwrap();
    let bad_out = blocker.join("lib.rs");
    let out = Command::new(assura_bin())
        .args([
            "--json",
            "ir",
            ir_path.to_str().unwrap(),
            "-o",
            bad_out.to_str().unwrap(),
        ])
        .output()
        .expect("failed to run assura --json ir -o");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "write fail should exit non-zero");
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("ir --json write fail must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"].as_str().unwrap_or("").contains("cannot")
            || v["error"].as_str().unwrap_or("").contains("write")
            || v["error"].as_str().unwrap_or("").contains("directory"),
        "expected write/mkdir error: {v}"
    );
    assert!(
        !stderr.contains("Error: cannot"),
        "human write error must not leak under --json: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `check-rust --json` on a file with no annotations is vacuous success (exit 0).
#[test]
fn check_rust_no_annotations_json_is_vacuous() {
    let tmp = unique_temp("assura_check_rust_vacuous");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("plain.rs");
    std::fs::write(&src, "fn foo(x: i32) -> i32 { x }\n").unwrap();

    let out = Command::new(assura_bin())
        .args(["check-rust", src.to_str().unwrap(), "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust --json on unannotated file");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "zero-annotation check-rust should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "check-rust --json no annotations must be JSON: {e}\nstdout={stdout}\nstderr={stderr}"
        )
    });
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(
        v["success"], true,
        "check-rust vacuous must set success next to ok: {v}"
    );
    assert_eq!(v["items"], 0, "{v}");
    assert_eq!(v["vacuous"], true, "{v}");
    assert_eq!(v["vacuous_reason"], "no inline contract annotations", "{v}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `check-rust --layer 0 --json` on an annotated file is structural only.
#[test]
fn check_rust_layer_zero_json_is_vacuous() {
    let tmp = unique_temp("assura_check_rust_layer0");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("ann.rs");
    std::fs::write(
        &src,
        "/// @requires a > 0\n/// @ensures result == a\nfn only_positive(a: i32) -> i32 { a }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args([
            "check-rust",
            src.to_str().unwrap(),
            "--layer",
            "0",
            "--json",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust --layer 0 --json");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "layer 0 check-rust should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("layer 0 check-rust must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["success"], true, "{v}");
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["vacuous"], true, "layer 0 must not look proved: {v}");
    assert_eq!(v["verified"], 0, "{v}");
    let reason = v["vacuous_reason"].as_str().unwrap_or("");
    assert!(
        reason.contains("layer 0"),
        "reason should say verification was skipped: {v}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Requires-only `check-rust --json` parses the annotation and proves nothing.
#[test]
fn check_rust_requires_only_json_is_vacuous() {
    let tmp = unique_temp("assura_check_rust_requires_only");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("ann.rs");
    std::fs::write(
        &src,
        "/// @requires a > 0\nfn only_positive(a: i32) -> i32 { a }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check-rust", src.to_str().unwrap(), "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust --json on requires-only file");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "requires-only check-rust should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "check-rust --json requires-only must be JSON: {e}\nstdout={stdout}\nstderr={stderr}"
        )
    });
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["success"], true, "{v}");
    assert_eq!(v["verified"], 0, "{v}");
    assert_eq!(
        v["vacuous"], true,
        "nothing SMT-verified must be vacuous: {v}"
    );
    let reason = v["vacuous_reason"].as_str().unwrap_or("");
    assert!(
        reason.contains("SMT-verified"),
        "reason should say nothing was SMT-verified: {v}"
    );
    assert!(v["items"].as_u64().unwrap_or(0) >= 1, "{v}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `check-rust --json` on a missing path must emit JSON (`error: not_found`), not bare stderr.
#[test]
fn check_rust_missing_path_json() {
    let out = Command::new(assura_bin())
        .args(["check-rust", "/no/such/check_rust/path.rs", "--json"])
        .output()
        .expect("failed to run assura check-rust --json missing");
    assert_eq!(
        out.status.code(),
        Some(1),
        "missing path should exit 1: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check-rust --json missing must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"], "not_found", "{v}");
    assert_eq!(v["path"], "/no/such/check_rust/path.rs");
    assert!(
        !stderr.contains("is not a file or directory"),
        "human missing-path error must not leak under --json: {stderr}"
    );
}

/// `check-rust --json --layer 99` must emit JSON and exit 2 (same gate as `check`).
#[test]
fn check_rust_invalid_layer_json() {
    let tmp = unique_temp("assura_check_rust_layer");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("ok.rs");
    std::fs::write(
        &src,
        "/// @ensures result == x\npub fn id(x: i64) -> i64 { x }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args([
            "check-rust",
            src.to_str().unwrap(),
            "--layer",
            "99",
            "--json",
        ])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust --layer 99 --json");
    assert_eq!(
        out.status.code(),
        Some(2),
        "invalid layer should exit 2: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "check-rust invalid layer --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}"
        )
    });
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"], "invalid_layer", "{v}");
    assert_eq!(v["layer"], 99);
    assert!(
        !stderr.contains("invalid --layer"),
        "human layer error must not leak under --json: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `check-rust --json` on unparseable Rust must emit `parse_failed` and exit 1.
#[test]
fn check_rust_parse_failed_json() {
    let tmp = unique_temp("assura_check_rust_parse_failed");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("broken.rs");
    std::fs::write(&src, "fn (\n").unwrap();

    let out = Command::new(assura_bin())
        .args(["check-rust", src.to_str().unwrap(), "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust --json on garbage");
    assert_eq!(
        out.status.code(),
        Some(1),
        "parse failure should exit 1: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check-rust parse fail --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"], "parse_failed", "{v}");
    assert!(
        !stderr.contains("Error:"),
        "human parse error must not leak under --json: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Directory scan must not succeed when an annotated `.rs` file fails to parse.
#[test]
fn check_rust_dir_unparseable_json() {
    let tmp = unique_temp("assura_check_rust_dir_parse");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("broken.rs"), "fn (\n").unwrap();

    let out = Command::new(assura_bin())
        .args(["check-rust", tmp.to_str().unwrap(), "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust --json on dir with garbage");
    assert_ne!(
        out.status.code(),
        Some(0),
        "dir with unparseable .rs must not exit 0: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check-rust dir parse --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["ok"], false, "{v}");
    assert!(
        v["error"] == "scan_failed" || v["error"] == "parse_failed",
        "expected scan_failed or parse_failed, got {v}"
    );
    assert!(
        !stderr.contains("Error:"),
        "human scan error must not leak under --json: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Directory scan human stderr must name the unparseable file (fail-closed).
#[test]
fn check_rust_dir_unparseable_names_file() {
    let tmp = unique_temp("assura_check_rust_dir_human");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("broken.rs"), "fn (\n").unwrap();

    let out = Command::new(assura_bin())
        .args(["check-rust", tmp.to_str().unwrap()])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust on dir with garbage");
    assert_ne!(
        out.status.code(),
        Some(0),
        "dir with unparseable .rs must not exit 0: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("broken.rs"),
        "human dir scan must name the failing file: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `check-rust --suggest` must collect unannotated functions, not treat them as
/// a successful "no inline contract annotations found" scan.
#[test]
fn check_rust_suggest_includes_unannotated_function() {
    let tmp = unique_temp("assura_check_rust_suggest_unann");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("plain.rs");
    std::fs::write(&src, "fn foo(x: i32) -> i32 { x }\n").unwrap();

    let out = Command::new(assura_bin())
        .args(["check-rust", src.to_str().unwrap(), "--suggest", "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust --suggest on unannotated fn");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "--suggest with unannotated candidates should exit 0: stdout={stdout} stderr={stderr}"
    );
    assert!(
        !format!("{stdout}{stderr}").contains("no inline contract annotations found"),
        "--suggest must not treat unannotated functions as an empty success: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check-rust --suggest --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["success"], true, "{v}");
    let candidates = v["suggest_candidates"]
        .as_array()
        .unwrap_or_else(|| panic!("suggest_candidates array required: {v}"));
    let names: Vec<String> = candidates
        .iter()
        .filter_map(|c| c.get("name").and_then(|n| n.as_str()).map(str::to_string))
        .collect();
    assert!(
        names.iter().any(|n| n == "foo"),
        "unannotated foo must be a suggest candidate: names={names:?} json={v} stderr={stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

fn check_rust_suggest_json(path: &std::path::Path, extra: &[&str]) -> (serde_json::Value, String) {
    let mut args = vec![
        "check-rust",
        path.to_str().expect("utf-8 temp path"),
        "--suggest",
        "--json",
    ];
    args.extend(extra);
    let out = Command::new(assura_bin())
        .args(&args)
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust --suggest --json");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "--suggest with unannotated candidates should exit 0: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check-rust --suggest --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["success"], true, "{v}");
    (v, stderr.into_owned())
}

fn suggest_candidate_names(v: &serde_json::Value) -> Vec<String> {
    v["suggest_candidates"]
        .as_array()
        .unwrap_or_else(|| panic!("suggest_candidates array required: {v}"))
        .iter()
        .filter_map(|c| c.get("name").and_then(|n| n.as_str()).map(str::to_string))
        .collect()
}

/// CLI syn walk must collect inherent impl methods, not only free functions.
#[test]
fn check_rust_suggest_includes_impl_method() {
    let tmp = unique_temp("assura_check_rust_suggest_impl");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("impl_foo.rs");
    std::fs::write(&src, "impl Foo { fn bar() {} }\n").unwrap();

    let (v, stderr) = check_rust_suggest_json(&src, &[]);
    let names = suggest_candidate_names(&v);
    assert!(
        names.iter().any(|n| n == "bar"),
        "impl method bar must be a suggest candidate: names={names:?} json={v} stderr={stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Directory scan plus syn walk must list unannotated names from `.rs` files.
#[test]
fn check_rust_suggest_directory_unannotated() {
    let tmp = unique_temp("assura_check_rust_suggest_dir");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("alpha.rs"), "fn alpha() {}\n").unwrap();
    std::fs::write(tmp.join("beta.rs"), "fn beta() {}\n").unwrap();

    let (v, stderr) = check_rust_suggest_json(&tmp, &[]);
    let names = suggest_candidate_names(&v);
    assert!(
        names.iter().any(|n| n == "alpha"),
        "directory --suggest must list alpha: names={names:?} json={v} stderr={stderr}"
    );
    assert!(
        names.iter().any(|n| n == "beta"),
        "directory --suggest must list beta: names={names:?} json={v} stderr={stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `--public-only` must drop private stubs and keep `pub fn`.
#[test]
fn check_rust_suggest_public_only() {
    let tmp = unique_temp("assura_check_rust_suggest_pubonly");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("vis.rs");
    // `priv` is a reserved keyword; use a private ident plus `pub fn pubf`.
    std::fs::write(&src, "fn priv_fn() {}\npub fn pubf() {}\n").unwrap();

    let (v, stderr) = check_rust_suggest_json(&src, &["--public-only"]);
    let names = suggest_candidate_names(&v);
    assert!(
        names.iter().any(|n| n == "pubf"),
        "public-only must keep pubf: names={names:?} json={v} stderr={stderr}"
    );
    assert!(
        names.iter().all(|n| n != "priv_fn"),
        "public-only must drop priv_fn: names={names:?} json={v} stderr={stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `check-rust --suggest` on a file that is already fully annotated is vacuous:
/// exit non-zero, do not report success.
#[test]
fn check_rust_suggest_annotated_only_exits_nonzero() {
    let tmp = unique_temp("assura_check_rust_suggest_ann");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let src = tmp.join("ann.rs");
    std::fs::write(
        &src,
        "/// @ensures result == x\npub fn id(x: i64) -> i64 { x }\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check-rust", src.to_str().unwrap(), "--suggest", "--json"])
        .current_dir(workspace_root())
        .output()
        .expect("failed to run check-rust --suggest on annotated-only file");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_ne!(
        out.status.code(),
        Some(0),
        "annotated-only --suggest must not exit 0: stdout={stdout} stderr={stderr}"
    );
    let combined = format!("{stdout}{stderr}").to_ascii_lowercase();
    assert!(
        combined.contains("nothing to suggest") || combined.contains("no unannotated"),
        "annotated-only --suggest must say there is nothing to suggest: stdout={stdout} stderr={stderr}"
    );
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("check-rust --suggest --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"], "nothing_to_suggest", "{v}");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `suggest-from-crash --json` without crash input must emit `missing_crash_input`.
#[test]
fn suggest_from_crash_missing_input_json() {
    let out = Command::new(assura_bin())
        .args(["suggest-from-crash", "--target", "src/lib.rs", "--json"])
        .output()
        .expect("failed to run suggest-from-crash --json missing input");
    assert_eq!(
        out.status.code(),
        Some(1),
        "missing crash input should exit 1: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "suggest-from-crash missing input --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}"
        )
    });
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"], "missing_crash_input", "{v}");
    assert!(
        !stderr.contains("Error: specify --crash-input"),
        "human missing-input error must not leak under --json: {stderr}"
    );
}

/// `suggest-from-crash --json` on a missing crash file must emit JSON and exit 1.
#[test]
fn suggest_from_crash_missing_file_json() {
    let out = Command::new(assura_bin())
        .args([
            "suggest-from-crash",
            "--crash-input",
            "/no/such/crash/artifact.bin",
            "--target",
            "src/lib.rs",
            "--json",
        ])
        .output()
        .expect("failed to run suggest-from-crash --json missing file");
    assert_eq!(
        out.status.code(),
        Some(1),
        "missing crash file should exit 1: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "suggest-from-crash missing file --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}"
        )
    });
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"], "crash_input_read_failed", "{v}");
    assert_eq!(v["path"], "/no/such/crash/artifact.bin");
    assert!(
        !stderr.contains("Error reading crash artifact"),
        "human crash-file error must not leak under --json: {stderr}"
    );
}

/// `suggest-from-crash --json` on a missing target must emit `target_not_found`.
#[test]
fn suggest_from_crash_missing_target_json() {
    let tmp = unique_temp("assura_suggest_crash_target");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let crash = tmp.join("crash-0001");
    std::fs::write(&crash, b"AAAA").unwrap();

    let out = Command::new(assura_bin())
        .args([
            "suggest-from-crash",
            "--crash-input",
            crash.to_str().unwrap(),
            "--target",
            "/no/such/suggest/target.rs",
            "--json",
        ])
        .output()
        .expect("failed to run suggest-from-crash --json missing target");
    assert_eq!(
        out.status.code(),
        Some(1),
        "missing target should exit 1: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!(
            "suggest-from-crash missing target --json must be JSON: {e}\nstdout={stdout}\nstderr={stderr}"
        )
    });
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["error"], "target_not_found", "{v}");
    assert_eq!(v["path"], "/no/such/suggest/target.rs");
    assert!(
        !stderr.contains("is not a file or directory"),
        "human missing-target error must not leak under --json: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

/// `infer --json` on a missing Rust file must emit JSON and exit 2.
#[test]
fn infer_missing_file_json() {
    let out = Command::new(assura_bin())
        .args(["infer", "/no/such/infer/path.rs", "--json"])
        .output()
        .expect("failed to run assura infer --json missing");
    assert_eq!(
        out.status.code(),
        Some(2),
        "missing infer path should exit 2: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
        panic!("infer --json missing must be JSON: {e}\nstdout={stdout}\nstderr={stderr}")
    });
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["success"], false, "{v}");
    assert_eq!(v["file"], "/no/such/infer/path.rs");
    assert!(
        v["error"].as_str().is_some_and(|e| !e.is_empty()),
        "expected error field: {v}"
    );
    assert!(
        !stderr.contains("Error:"),
        "human infer error must not leak under --json: {stderr}"
    );
}
