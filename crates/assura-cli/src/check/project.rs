//! Project-mode check: multi-file resolve + type-check.

use super::super::*;

// ---------------------------------------------------------------------------
// Project-mode check: resolve, type-check, and SMT-verify all .assura files
// ---------------------------------------------------------------------------

/// Convert type-check warnings (e.g. A04008) into file-tagged diagnostics.
/// Project mode must copy `TypedFile.warnings` the same way single-file `compile` does.
pub(crate) fn typed_warnings_to_diags(
    warnings: &[assura_types::TypeError],
    filename: &str,
) -> Vec<assura_diagnostics::Diagnostic> {
    warnings
        .iter()
        .map(|w| {
            let mut d: assura_diagnostics::Diagnostic = w.clone().into();
            d.severity = assura_diagnostics::Severity::Warning;
            d.with_file(filename)
        })
        .collect()
}

/// Map a module key (`a`, `pkg.sub`) to an on-disk `.assura` path under the
/// project root (filesystem-derived modules use dotted path segments).
fn module_key_to_path(project_root: &Path, module_path: &str) -> std::path::PathBuf {
    let mut path = project_root.to_path_buf();
    for segment in module_path.split('.') {
        path.push(segment);
    }
    path.set_extension("assura");
    path
}

/// Path printed for one project module.
///
/// Uses the file that was read when `source_path` is set. Falls back to
/// [`module_key_to_path`] only when resolve had no filesystem path.
pub(crate) fn project_report_path(
    project_root: &Path,
    module_path: &str,
    source_path: Option<&Path>,
) -> String {
    if let Some(path) = source_path {
        path.display().to_string()
    } else {
        module_key_to_path(project_root, module_path)
            .display()
            .to_string()
    }
}

/// Vacuous, weak-spec, and mutation-cap lines for one verified clause.
///
/// The strings match `assura_smt::display::verified_clause_notes`. The
/// values come from `to_json_value` so this crate still packages against
/// crates.io `assura-smt` 0.8.3, which has no `weak_spec` field.
pub(crate) fn verified_notes_from_smt_json(value: &serde_json::Value) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(reason) = value.get("vacuous_reason").and_then(|v| v.as_str()) {
        notes.push(format!("(vacuous: {reason})"));
    }
    if let Some(items) = value.get("weak_spec").and_then(|v| v.as_array()) {
        for item in items {
            if let Some(desc) = item.as_str() {
                notes.push(format!("(weak spec: {desc})"));
            }
        }
    }
    if let Some(dropped) = value.get("mutation_dropped").and_then(|v| v.as_u64())
        && dropped > 0
    {
        notes.push(format!("(mutation: {dropped} sites not checked, cap 8)"));
    }
    notes
}

/// JSON gets the same dependency warnings the human path prints.
pub(crate) fn attach_dep_warnings(report: &mut serde_json::Value, warnings: &[String]) {
    if !warnings.is_empty() {
        report["dependency_warnings"] = serde_json::json!(warnings);
    }
}

/// Human line for one project-mode counterexample.
///
/// `filename` is the on-disk path. `model` is the raw solver text and is
/// passed through so the summary can fall back to it when `counter_model`
/// has no variables.
pub(crate) fn format_project_counterexample_line(
    filename: &str,
    clause_desc: &str,
    counter_model: &Option<assura_smt::CounterexampleModel>,
    model: &str,
) -> String {
    let summary = project_counterexample_summary(counter_model, model);
    format!("{filename}: {clause_desc} ... {summary}")
}

/// Cleaned counterexample text shared by the human line and the A05100 diagnostic.
pub(crate) fn project_counterexample_summary(
    counter_model: &Option<assura_smt::CounterexampleModel>,
    model: &str,
) -> String {
    format_counterexample_summary(counter_model, model)
}

/// A05100 message for one project-mode counterexample.
pub(crate) fn project_counterexample_diag_message(clause_desc: &str, summary: &str) -> String {
    format!("verification failed for {clause_desc}: {summary}")
}

/// `ERR` header for type errors in one project file.
pub(crate) fn format_project_error_header(filename: &str, count: usize) -> String {
    format!("ERR {filename}: {count} error(s)")
}

/// One type-error line in project mode. `filename` is the on-disk path.
pub(crate) fn format_project_type_error_line(filename: &str, code: &str, message: &str) -> String {
    format!("  {filename}: {code}: {message}")
}

pub(crate) fn run_check_project(
    project_dir: &Path,
    output_mode: OutputMode,
    verbosity: Verbosity,
    config: &CompilerConfig,
    showcase_only: bool,
    strict: bool,
) {
    let (project_root, dep_map, dep_warnings) = load_project_deps(project_dir);

    if output_mode == OutputMode::Human {
        eprintln!("Checking project at {}", project_root.display());
        if showcase_only {
            eprintln!("  (showcase-only: files with SHOWCASE header)");
        }
    }
    for w in &dep_warnings {
        if output_mode == OutputMode::Human {
            eprintln!("Warning: {w}");
        }
    }

    let (resolved_files, warnings) =
        match assura_resolve::discover_and_resolve_project_with_deps(&project_root, &dep_map) {
            Ok(pair) => pair,
            Err(errors) => {
                // The only discover Err today is "no .assura files".
                // Same object as a finished project check, not a bare array.
                // Exit 2 matches a missing file and `assura fmt` on an empty dir.
                let diags: Vec<_> = errors
                    .iter()
                    .map(|e| {
                        let msg = e.to_string();
                        // Map resolve errors onto real catalog codes only.
                        let code = if msg.to_ascii_lowercase().contains("circular") {
                            "A02005"
                        } else {
                            "A02010"
                        };
                        assura_diagnostics::Diagnostic::error(code, msg, 0..0)
                            .with_file(project_root.display().to_string())
                    })
                    .collect();
                if output_mode == OutputMode::Json {
                    let mut report = serde_json::json!({
                        "project": project_root.display().to_string(),
                        "modules": 0,
                        "bindings": 0,
                        "errors": diags.len(),
                        "success": false,
                        "results": [],
                        "diagnostics": diags,
                    });
                    attach_dep_warnings(&mut report, &dep_warnings);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&report).unwrap_or_default()
                    );
                } else {
                    for e in &errors {
                        eprintln!("Error: {e}");
                    }
                }
                process::exit(2);
            }
        };

    let mut total_errors = 0usize;
    let mut total_modules = 0usize;
    let mut total_bindings = 0usize;
    let mut module_results: Vec<serde_json::Value> = Vec::new();
    let mut all_diags: Vec<assura_diagnostics::Diagnostic> = Vec::new();

    // discover_and_resolve returns per-module resolution failures in `warnings`.
    // Count them as project errors so a missing import fails the check.
    for issue in &warnings {
        total_errors += 1;
        if output_mode == OutputMode::Human {
            eprintln!("Error: {issue}");
        } else {
            let code = if issue.to_ascii_lowercase().contains("circular") {
                "A02005"
            } else {
                "A02010"
            };
            all_diags.push(
                assura_diagnostics::Diagnostic::error(code, issue.clone(), 0..0)
                    .with_file(project_root.display().to_string()),
            );
        }
    }

    // Module map keys are declared `module a.b` names (or filesystem-derived
    // dotted paths), not on-disk paths. Walk the files once so reports use
    // the path that was read. This stays in the CLI: cargo package verifies
    // this crate against the published assura-resolve, which has no path field.
    let (module_files, module_path_warnings) = collect_module_source_paths(&project_root);
    for w in &module_path_warnings {
        if output_mode == OutputMode::Human {
            eprintln!("Warning: {w}");
        }
    }
    let showcase_modules = if showcase_only {
        collect_showcase_module_names(&project_root)
    } else {
        std::collections::HashSet::new()
    };

    // Type-check each resolved file with cross-module type information
    let modules_map = resolved_files.clone();
    for (module_path, resolved) in resolved_files {
        if showcase_only && !showcase_modules.contains(&module_path) {
            continue;
        }
        total_modules += 1;
        let filename = project_report_path(
            &project_root,
            &module_path,
            module_files
                .get(&module_path)
                .map(std::path::PathBuf::as_path),
        );
        match assura_types::TypeChecker::new()
            .config(config.type_check.clone())
            .modules(modules_map.clone())
            .check(resolved)
        {
            Ok(typed) => {
                let bindings = typed.type_env.len();
                total_bindings += bindings;
                let symbols = typed.resolved.symbols.symbols.len();

                let warn_diags = typed_warnings_to_diags(&typed.warnings, &filename);
                all_diags.extend(warn_diags.iter().cloned());

                // SMT verify (same as single-file check). Without this,
                // `assura check <dir>` only resolved/type-checked and
                // silently accepted counterexamples (dogfood R85).
                let mut module_verify_errors = 0usize;
                let mut verify_summaries: Vec<serde_json::Value> = Vec::new();
                if config.verify.layer >= 1 {
                    let results = assura_pipeline::verify_typed(&typed, &filename, config);
                    let decl_spans = build_decl_span_map(&Some(typed.resolved.source.clone()));
                    for r in &results {
                        let span = lookup_clause_span(r.clause_desc(), &decl_spans);
                        match r {
                            assura_smt::VerificationResult::Verified { clause_desc, .. } => {
                                if output_mode == OutputMode::Human && verbosity != Verbosity::Quiet
                                {
                                    eprintln!("    {clause_desc} ... verified");
                                    for note in verified_notes_from_smt_json(&r.to_json_value()) {
                                        eprintln!("      {note}");
                                    }
                                }
                            }
                            assura_smt::VerificationResult::Counterexample {
                                clause_desc,
                                model,
                                counter_model,
                            } => {
                                module_verify_errors += 1;
                                total_errors += 1;
                                let summary = project_counterexample_summary(counter_model, model);
                                if output_mode == OutputMode::Human {
                                    eprintln!(
                                        "    {}",
                                        format_project_counterexample_line(
                                            &filename,
                                            clause_desc,
                                            counter_model,
                                            model,
                                        )
                                    );
                                }
                                all_diags.push(
                                    assura_diagnostics::Diagnostic::error(
                                        "A05100",
                                        project_counterexample_diag_message(clause_desc, &summary),
                                        span,
                                    )
                                    .with_file(filename.clone()),
                                );
                            }
                            assura_smt::VerificationResult::Timeout { clause_desc } => {
                                module_verify_errors += 1;
                                total_errors += 1;
                                if output_mode == OutputMode::Human {
                                    eprintln!(
                                        "    {}",
                                        super::report::verification_timeout_message(clause_desc)
                                    );
                                }
                                all_diags.push(
                                    assura_diagnostics::Diagnostic::error(
                                        "A05101",
                                        super::report::verification_timeout_message(clause_desc),
                                        span,
                                    )
                                    .with_file(filename.clone()),
                                );
                            }
                            assura_smt::VerificationResult::Unknown {
                                clause_desc,
                                reason,
                            } => {
                                let known = assura_smt::is_known_smt_limitation(reason);
                                if output_mode == OutputMode::Human {
                                    let tag = if known { "skipped" } else { "unknown" };
                                    eprintln!("    {clause_desc} ... {tag} ({reason})");
                                }
                                let diag = unknown_limitation_diagnostic(
                                    &filename,
                                    clause_desc,
                                    reason,
                                    span,
                                    strict,
                                );
                                if diag.is_error() {
                                    module_verify_errors += 1;
                                    total_errors += 1;
                                }
                                all_diags.push(diag);
                            }
                        }
                        verify_summaries.push(r.to_json_value());
                    }
                    super::report::suppress_a04008_for_file(&mut all_diags, &results, &filename);
                }
                if output_mode == OutputMode::Human {
                    for w in &warn_diags {
                        let kept = all_diags.iter().any(|d| {
                            d.code == w.code && d.message == w.message && d.file == w.file
                        });
                        if kept {
                            eprintln!("  {}: {}", w.code, w.message);
                        }
                    }
                }

                let status = if module_verify_errors > 0 {
                    "error"
                } else {
                    "ok"
                };
                if output_mode == OutputMode::Human {
                    if module_verify_errors > 0 {
                        eprintln!(
                            "ERR {module_path}: {symbols} symbol(s), {bindings} binding(s), {module_verify_errors} verify error(s)"
                        );
                    } else {
                        eprintln!("OK  {module_path}: {symbols} symbol(s), {bindings} binding(s)");
                    }
                } else {
                    module_results.push(serde_json::json!({
                        "module": module_path,
                        "status": status,
                        "symbols": symbols,
                        "bindings": bindings,
                        "errors": module_verify_errors,
                        "verification": verify_summaries,
                    }));
                }
            }
            Err((errors, _returned_resolved)) => {
                total_errors += errors.len();
                if output_mode == OutputMode::Human {
                    eprintln!("{}", format_project_error_header(&filename, errors.len()));
                    for err in &errors {
                        eprintln!(
                            "{}",
                            format_project_type_error_line(
                                &filename,
                                err.code.as_str(),
                                &err.message
                            )
                        );
                    }
                } else {
                    module_results.push(serde_json::json!({
                        "module": module_path,
                        "status": "error",
                        "errors": errors.len(),
                        "messages": errors.iter().map(|e| {
                            serde_json::json!({
                                "code": e.code.as_str(),
                                "message": e.message,
                            })
                        }).collect::<Vec<_>>(),
                    }));
                }
                for err in &errors {
                    all_diags.push(
                        assura_diagnostics::Diagnostic::error(
                            err.code.as_str(),
                            err.message.clone(),
                            err.span.clone(),
                        )
                        .with_file(filename.clone()),
                    );
                }
            }
        }
    }

    let vacuous_showcase = showcase_only && total_modules == 0 && total_errors == 0;

    if output_mode == OutputMode::Json {
        let mut report = serde_json::json!({
            "project": project_root.display().to_string(),
            "modules": total_modules,
            "bindings": total_bindings,
            "errors": total_errors,
            "success": total_errors == 0,
            "results": module_results,
            "diagnostics": all_diags,
        });
        attach_dep_warnings(&mut report, &dep_warnings);
        if !module_path_warnings.is_empty() {
            report["module_path_warnings"] = serde_json::json!(module_path_warnings);
        }
        if showcase_only {
            report["showcase_only"] = serde_json::json!(true);
        }
        if vacuous_showcase {
            report["vacuous"] = serde_json::json!(true);
            report["vacuous_reason"] = serde_json::json!(
                "no SHOWCASE-marked modules matched; check demos with // SHOWCASE headers"
            );
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    } else {
        eprintln!();
        eprintln!(
            "Project: {total_modules} module(s), {total_bindings} binding(s), {total_errors} error(s)"
        );
        if vacuous_showcase {
            eprintln!("Warning: --showcase-only matched 0 files (no // SHOWCASE headers found).");
        }
    }

    if total_errors > 0 {
        process::exit(1);
    }
}

/// `(key, declared)`. `declared` is true when the source has a `module` path.
fn module_claim(project_root: &Path, file_path: &Path, src: &str) -> (String, bool) {
    let fs_path = file_path
        .strip_prefix(project_root)
        .unwrap_or(file_path)
        .with_extension("")
        .to_string_lossy()
        .replace(['/', '\\'], ".");
    match assura_parser::parse(src) {
        (Some(ast), _) => ast
            .module
            .as_ref()
            .map(|m| (m.path.join("."), true))
            .unwrap_or((fs_path, false)),
        (None, _) => (fs_path, false),
    }
}

/// Declared `module a.b` key, or the filesystem-derived dotted path.
fn module_key_for_source(project_root: &Path, file_path: &Path, src: &str) -> String {
    module_claim(project_root, file_path, src).0
}

/// Map each module key to the `.assura` file that was read.
///
/// A declared `module` wins over a module-less file with the same key.
/// Two claims of the same kind keep the first file walked. Either clash
/// is returned as a warning and does not fail the check.
fn collect_module_source_paths(
    project_root: &Path,
) -> (
    std::collections::HashMap<String, std::path::PathBuf>,
    Vec<String>,
) {
    let mut claims: std::collections::HashMap<String, (std::path::PathBuf, bool)> =
        std::collections::HashMap::new();
    let mut warnings = Vec::new();
    let mut files = Vec::new();
    crate::shared::collect_assura_files(project_root, &mut files);
    for file_path in files {
        let Ok(src) = std::fs::read_to_string(&file_path) else {
            continue;
        };
        let (key, declared) = module_claim(project_root, &file_path, &src);
        let previous = claims
            .get(&key)
            .map(|(path, was_declared)| (path.clone(), *was_declared));
        match previous {
            Some((prev_path, _)) if prev_path == file_path => {}
            Some((prev_path, prev_declared)) => {
                let replace = declared && !prev_declared;
                let kept = if replace {
                    file_path.display().to_string()
                } else {
                    prev_path.display().to_string()
                };
                warnings.push(format!(
                    "module `{key}` is claimed by {} and {}; keeping {kept}",
                    prev_path.display(),
                    file_path.display(),
                ));
                if replace {
                    claims.insert(key, (file_path, true));
                }
            }
            None => {
                claims.insert(key, (file_path, declared));
            }
        }
    }
    let paths = claims
        .into_iter()
        .map(|(key, (path, _))| (key, path))
        .collect();
    (paths, warnings)
}

/// Walk `.assura` files under `project_root` and return module keys whose
/// first few lines contain `SHOWCASE` (must-pass demos).
///
/// Keys match resolve's discovery: declared `module a.b` path, else the
/// filesystem-derived dotted path.
fn collect_showcase_module_names(project_root: &Path) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
    let mut files = Vec::new();
    crate::shared::collect_assura_files(project_root, &mut files);
    for file_path in files {
        let Ok(src) = std::fs::read_to_string(&file_path) else {
            continue;
        };
        let head: String = src.lines().take(8).collect::<Vec<_>>().join("\n");
        if !head.contains("SHOWCASE") {
            continue;
        }
        names.insert(module_key_for_source(project_root, &file_path, &src));
    }
    names
}

#[cfg(test)]
mod showcase_path_tests {
    use super::collect_showcase_module_names;
    use std::fs;

    #[test]
    fn collect_showcase_uses_declared_module_name() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("hb.assura"),
            "// SHOWCASE\nmodule tls.heartbeat;\ncontract C { requires { true } ensures { true } }\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("other.assura"),
            "module other;\ncontract D { requires { true } ensures { true } }\n",
        )
        .unwrap();
        let names = collect_showcase_module_names(dir.path());
        assert!(
            names.contains("tls.heartbeat"),
            "expected declared module name, got {names:?}"
        );
        assert!(!names.contains("other"));
    }

    #[test]
    fn module_source_path_keeps_hb_assura() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hb.assura");
        fs::write(
            &file,
            "module tls.heartbeat;\ncontract C { requires { true } ensures { true } }\n",
        )
        .unwrap();
        let (paths, warnings) = super::collect_module_source_paths(dir.path());
        assert!(warnings.is_empty(), "{warnings:?}");
        let found = paths.get("tls.heartbeat").expect("declared module key");
        assert_eq!(found, &file);
        let shown = super::project_report_path(dir.path(), "tls.heartbeat", Some(found));
        assert!(shown.ends_with("hb.assura"), "{shown}");
        assert!(!shown.contains("tls/heartbeat.assura"), "{shown}");
    }

    #[test]
    fn declared_module_keeps_its_file_when_a_path_key_matches() {
        let dir = tempfile::tempdir().unwrap();
        let declared = dir.path().join("a.assura");
        let fallback = dir.path().join("foo.assura");
        fs::write(
            &declared,
            "module foo;\ncontract C { requires { true } ensures { true } }\n",
        )
        .unwrap();
        fs::write(
            &fallback,
            "contract D { requires { true } ensures { true } }\n",
        )
        .unwrap();
        let (paths, warnings) = super::collect_module_source_paths(dir.path());
        assert_eq!(paths.get("foo"), Some(&declared));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let warning = &warnings[0];
        assert!(warning.contains("a.assura"), "{warning}");
        assert!(warning.contains("foo.assura"), "{warning}");
    }

    #[test]
    fn two_declared_modules_keep_one_file_and_warn() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.assura");
        let second = dir.path().join("second.assura");
        let body = "module foo;\ncontract C { requires { true } ensures { true } }\n";
        fs::write(&first, body).unwrap();
        fs::write(&second, body).unwrap();
        let (paths, warnings) = super::collect_module_source_paths(dir.path());
        let kept = paths.get("foo").expect("one module");
        assert!(kept == &first || kept == &second, "{kept:?}");
        assert_eq!(paths.len(), 1);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let warning = &warnings[0];
        assert!(warning.contains("first.assura"), "{warning}");
        assert!(warning.contains("second.assura"), "{warning}");
    }

    #[test]
    fn collect_showcase_skips_node_modules_and_target() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("node_modules")).unwrap();
        fs::create_dir_all(dir.path().join("target")).unwrap();
        fs::write(
            dir.path().join("ok.assura"),
            "// SHOWCASE\ncontract E { requires { true } ensures { true } }\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("node_modules/v.assura"),
            "// SHOWCASE\ncontract V { requires { true } ensures { false } }\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("target/h.assura"),
            "// SHOWCASE\ncontract H { requires { true } ensures { false } }\n",
        )
        .unwrap();
        let names = collect_showcase_module_names(dir.path());
        assert!(
            names.contains("ok"),
            "expected the project file, got {names:?}"
        );
        assert!(
            !names.contains("node_modules.v"),
            "vendor file was collected: {names:?}"
        );
        assert!(
            !names.contains("target.h"),
            "target file was collected: {names:?}"
        );
    }

    #[test]
    fn collect_showcase_falls_back_to_file_path() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("echo.assura"),
            "// SHOWCASE\ncontract E { requires { true } ensures { true } }\n",
        )
        .unwrap();
        let names = collect_showcase_module_names(dir.path());
        assert!(
            names.contains("echo"),
            "expected filesystem module key, got {names:?}"
        );
    }
}
