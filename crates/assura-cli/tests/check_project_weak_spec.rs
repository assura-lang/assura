//! Directory `assura check` must print the same weak-spec note as one file.

mod common;

use common::assura_bin;
use std::process::Command;

#[test]
fn directory_check_prints_weak_spec_and_exits_0() {
    let dir = std::env::temp_dir().join(format!("assura_dir_weak_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("Double.assura"),
        "\
contract Double {
  input(x: Int)
  output(result: Int)
  requires { x >= 0 }
  ensures { result >= 0 }
}
",
    )
    .unwrap();
    std::fs::write(
        dir.join("Double.ir"),
        "\
module double {
  fn #0 : ($0: Int) -> Int ! pure
  {
    $1 = load $0 : Int
    $2 = arith add $0 $1 : Int
    $result = load $2 : Int
  }
}
",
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
        "a surviving weak ensures stays exit 0: {stderr}\n{stdout}"
    );
    let combined = format!("{stderr}{stdout}");
    assert!(
        combined.contains("(weak spec: + -> -)"),
        "directory check must name the surviving edit, got: {combined}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
