//! Single-file `assura check` must emit A05100 when an ensures is false.
//! The project-mode helpers can stay green if this match arm is deleted.

mod common;

use common::assura_bin;
use std::process::Command;

#[test]
fn single_file_counterexample_emits_a05100() {
    let dir = std::env::temp_dir().join(format!("assura_ce_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("BadBound.assura");
    std::fs::write(
        &file,
        "\
contract BadBound {
  input(x: Int)
  requires { x > 0 }
  ensures { x < 0 }
}
",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check", file.to_str().unwrap()])
        .output()
        .expect("failed to run assura check");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !out.status.success(),
        "a false ensures must fail the check: {stderr}\n{stdout}"
    );
    let combined = format!("{stderr}{stdout}");
    assert!(
        combined.contains("A05100"),
        "single-file counterexample must be A05100, got: {combined}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
