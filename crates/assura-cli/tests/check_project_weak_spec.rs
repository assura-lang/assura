//! Directory check must print weak-spec notes, not only "verified".

mod common;

use common::{assura_bin, unique_temp};
use std::process::Command;

#[test]
fn project_check_prints_weak_spec_note() {
    let dir = unique_temp("assura_project_weak_spec");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("Double.assura"),
        "contract Double {\n  input(x: Int)\n  output(result: Int)\n  requires { x >= 0 }\n  ensures { result >= 0 }\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("Double.ir"),
        "module double {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $1 = load $0 : Int\n    $2 = arith add $0 $1 : Int\n    $result = load $2 : Int\n  }\n}\n",
    )
    .unwrap();

    let out = Command::new(assura_bin())
        .args(["check", dir.to_str().unwrap()])
        .output()
        .expect("failed to run assura check");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "weak spec must not fail the process: {stderr}\n{stdout}"
    );
    let combined = format!("{stderr}{stdout}");
    assert!(
        combined.contains("(weak spec: + -> -)"),
        "directory check must name the survived edit: {stderr}\n{stdout}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
