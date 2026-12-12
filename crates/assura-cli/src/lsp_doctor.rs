use super::*;

// `assura lsp` -- start the LSP server
// ---------------------------------------------------------------------------

pub(crate) fn run_lsp() {
    let rt = tokio::runtime::Runtime::new().expect("failed to create tokio runtime");
    rt.block_on(async {
        let stdin = tokio::io::stdin();
        let stdout = tokio::io::stdout();
        let (service, socket) = tower_lsp::LspService::new(assura_lsp::AssuraLanguageServer::new);
        tower_lsp::Server::new(stdin, stdout, socket)
            .serve(service)
            .await;
    });
}

// ---------------------------------------------------------------------------
// `assura doctor` -- check installation health
// ---------------------------------------------------------------------------

pub(crate) fn run_doctor(output_mode: OutputMode, verbosity: Verbosity) {
    let mut checks: Vec<serde_json::Value> = Vec::new();

    let version = env!("CARGO_PKG_VERSION");

    // rustc
    let (rustc_status, rustc_detail) =
        match process::Command::new("rustc").arg("--version").output() {
            Ok(out) if out.status.success() => {
                let ver = String::from_utf8_lossy(&out.stdout);
                let ver = ver.trim().strip_prefix("rustc ").unwrap_or(ver.trim());
                ("ok", ver.to_string())
            }
            _ => ("optional", "not found".into()),
        };
    checks.push(serde_json::json!({
        "name": "rustc", "status": rustc_status, "detail": rustc_detail,
        "required": false,
    }));

    // cargo
    let (cargo_status, cargo_detail) =
        match process::Command::new("cargo").arg("--version").output() {
            Ok(out) if out.status.success() => {
                let ver = String::from_utf8_lossy(&out.stdout);
                let ver = ver.trim().strip_prefix("cargo ").unwrap_or(ver.trim());
                ("ok", ver.to_string())
            }
            _ => ("optional", "not found".into()),
        };
    checks.push(serde_json::json!({
        "name": "cargo", "status": cargo_status, "detail": cargo_detail,
        "required": false,
    }));

    // z3
    let (z3_status, z3_detail) = match process::Command::new("z3").arg("--version").output() {
        Ok(out) if out.status.success() => {
            let ver = String::from_utf8_lossy(&out.stdout);
            let ver = ver.trim();
            let short = ver
                .strip_prefix("Z3 version ")
                .and_then(|s| s.split_whitespace().next())
                .unwrap_or(ver);
            ("ok", short.to_string())
        }
        _ => ("optional", "not found".into()),
    };
    checks.push(serde_json::json!({
        "name": "z3", "status": z3_status, "detail": z3_detail,
        "required": false,
    }));

    // cvc5 (optional)
    let (cvc5_status, cvc5_detail) = match process::Command::new("cvc5").arg("--version").output() {
        Ok(out) if out.status.success() => {
            let ver = String::from_utf8_lossy(&out.stdout);
            let ver = ver.trim();
            let short = ver.lines().next().unwrap_or(ver);
            ("ok", short.to_string())
        }
        _ => ("optional", "not found".into()),
    };
    checks.push(serde_json::json!({
        "name": "cvc5", "status": cvc5_status, "detail": cvc5_detail,
        "required": false,
    }));

    // wasm target (optional)
    let (wasm_status, wasm_detail): (&str, String) = match process::Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
    {
        Ok(out) if out.status.success() => {
            let installed = String::from_utf8_lossy(&out.stdout);
            if installed.contains("wasm32") {
                ("ok", "installed".into())
            } else {
                ("optional", "not installed".into())
            }
        }
        _ => ("optional", "unknown (rustup not found)".into()),
    };
    checks.push(serde_json::json!({
        "name": "wasm_target", "status": wasm_status, "detail": wasm_detail,
        "required": false,
    }));

    if output_mode == OutputMode::Json {
        let json = serde_json::json!({
            "assura": version,
            "ok": true,
            "checks": checks,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&json).unwrap_or_default()
        );
    } else if verbosity != Verbosity::Quiet {
        println!("Assura Doctor");
        println!("  {:<14} v{version}", "assura:");
        for c in &checks {
            let name = c["name"].as_str().unwrap_or("?");
            let status = c["status"].as_str().unwrap_or("?");
            let detail = c["detail"].as_str().unwrap_or("");
            let (label, pad) = match name {
                "rustc" => ("rustc:", 14usize),
                "cargo" => ("cargo:", 14),
                "z3" => ("z3:", 14),
                "cvc5" => ("cvc5:", 14),
                "wasm_target" => ("wasm target:", 14),
                other => (other, 14),
            };
            let status_label = match status {
                "ok" => "OK",
                "missing" => "MISSING",
                _ => "OPTIONAL",
            };
            // Match historical layout: "  rustc:        1.97.0 ... OK"
            println!("  {label:<pad$} {detail} ... {status_label}");
            if name == "rustc" && status != "ok" {
                println!(
                    "                Optional: needed for `assura build` (https://rustup.rs/)."
                );
                println!("                `assura check` works without a local rustc.");
            }
            if name == "cargo" && status != "ok" {
                println!(
                    "                Optional: needed for `assura build` / `cargo test` on generated Rust."
                );
            }
            if name == "z3" && status != "ok" {
                println!(
                    "                Optional: standalone `z3` CLI (brew install z3 / libz3-dev)."
                );
                println!("                `assura check` already links Z3 via the z3 crate.");
            }
            if name == "cvc5" && status != "ok" {
                println!("                {}", cvc5_missing_hint());
            }
            if name == "wasm_target" && detail.contains("not installed") {
                println!("                Install: rustup target add wasm32-wasip1");
            }
        }
        println!();
        println!("`assura check` is ready. rustc/cargo are for `assura build`;");
        println!("the standalone `z3` CLI and cvc5 are optional.");
    }
}

/// Human hint when `cvc5 --version` fails.
///
/// `scripts/setup-cvc5.sh` downloads libraries for building Assura. It does
/// not put the `cvc5` program on `PATH`, and a cargo install does not
/// include that script. `assura check` uses the linked Z3 library unless
/// the user passes `--solver cvc5`.
fn cvc5_missing_hint() -> &'static str {
    "Optional: `assura check --solver cvc5` needs the cvc5 program on PATH. Z3 is already linked."
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::cvc5_missing_hint;

    #[test]
    fn cvc5_missing_hint_does_not_point_at_the_build_script() {
        let hint = cvc5_missing_hint();
        assert!(hint.contains("--solver cvc5"), "{hint}");
        assert!(hint.contains("PATH"), "{hint}");
        assert!(
            !hint.contains("setup-cvc5.sh"),
            "doctor must not send users to the native build script: {hint}"
        );
    }

    #[test]
    fn doctor_assura_row_lines_up_with_tool_rows() {
        let assura = format!("  {:<14} v0.9.0", "assura:");
        let rustc = format!("  {:<14} 1.0.0 ... OK", "rustc:");
        let assura_col = assura.find('v').expect("version");
        let rustc_col = rustc.find('1').expect("rustc version");
        assert_eq!(assura_col, rustc_col, "assura={assura:?} rustc={rustc:?}");
    }

    #[test]
    fn z3_version_prefix_strip() {
        // run_doctor extracts the Z3 version with this logic:
        let ver = "Z3 version 4.13.0 - 64 bit";
        let short = ver
            .strip_prefix("Z3 version ")
            .and_then(|s| s.split_whitespace().next())
            .unwrap_or(ver);
        assert_eq!(short, "4.13.0");
    }

    #[test]
    fn z3_version_unexpected_format_falls_back() {
        let ver = "z3 unknown format";
        let short = ver
            .strip_prefix("Z3 version ")
            .and_then(|s| s.split_whitespace().next())
            .unwrap_or(ver);
        // Falls back to the full string when prefix doesn't match.
        assert_eq!(short, "z3 unknown format");
    }

    #[test]
    fn rustc_version_prefix_strip() {
        let ver = "rustc 1.85.0 (4d91de4e4 2025-02-17)";
        let short = ver.strip_prefix("rustc ").unwrap_or(ver);
        assert_eq!(short, "1.85.0 (4d91de4e4 2025-02-17)");
    }

    #[test]
    fn cargo_version_prefix_strip() {
        let ver = "cargo 1.85.0 (d73d2caf9 2024-12-31)";
        let short = ver.strip_prefix("cargo ").unwrap_or(ver);
        assert_eq!(short, "1.85.0 (d73d2caf9 2024-12-31)");
    }
}
