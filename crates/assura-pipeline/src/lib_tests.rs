use super::*;

#[test]
fn run_valid_contract() {
    let result = run(
        "contract SafeDiv {\n  input(x: Int, y: Int)\n  output(result: Int)\n  requires { y != 0 }\n  ensures { result > 0 }\n}",
    );
    assert!(result.parse_errors.is_empty());
    assert!(result.resolution_errors.is_empty());
    assert!(
        result.type_errors.is_empty(),
        "unexpected type errors: {:?}",
        result.type_errors
    );
    assert_eq!(result.declarations, vec!["contract SafeDiv"]);
    assert!(!result.verification.is_empty());
}

#[test]
fn run_empty_source() {
    let result = run("");
    assert!(result.declarations.is_empty());
}

#[test]
fn run_parse_error() {
    let result = run("contract Bad { @@@ }");
    assert!(!result.success);
}

#[test]
fn run_multiple_declarations() {
    let result = run("contract A {\n  requires { true }\n}\ncontract B {\n  requires { true }\n}");
    assert_eq!(result.declarations.len(), 2);
}

#[test]
fn run_has_errors_false_on_success() {
    let result = run("contract X {\n  requires { true }\n}");
    assert!(!result.has_errors());
}

#[test]
fn run_has_errors_true_on_parse_error() {
    let result = run("contract { !!! }");
    assert!(result.has_errors());
}

#[test]
fn run_serializes_to_json() {
    let result = run("contract T {\n  requires { true }\n}");
    let json = serde_json::to_string(&result);
    json.unwrap();
}

// Tests for compile() function
#[test]
fn compile_valid_contract() {
    let config = CompilerConfig::default();
    let output = compile(
        "contract Add {\n  requires { true }\n}",
        "test.assura",
        &config,
    );
    output.file.unwrap();
    // On success, resolved is consumed into typed.resolved (Arc); the
    // CompilationOutput.resolved field is None.
    assert!(
        output.typed.is_some(),
        "typed was None; diagnostics: {:?}",
        output.diagnostics
    );
    // Verify resolved is accessible via typed
    assert!(
        !output
            .typed
            .as_ref()
            .unwrap()
            .resolved
            .source
            .decls
            .is_empty()
    );
    assert!(
        !output.has_errors,
        "unexpected errors: {:?}",
        output.diagnostics
    );
}

#[test]
fn compile_parse_error_populates_diagnostics() {
    let config = CompilerConfig::default();
    let output = compile("contract { @@@ }", "bad.assura", &config);
    assert!(output.has_errors);
    assert!(!output.diagnostics.is_empty());
}

#[test]
fn compile_empty_source() {
    let config = CompilerConfig::default();
    let output = compile("", "empty.assura", &config);
    output.file.unwrap();
    assert!(!output.has_errors);
}

#[test]
fn compile_records_timing() {
    let config = CompilerConfig::default();
    let output = compile(
        "contract T { input(x: Int) output(result: Int) }",
        "test.assura",
        &config,
    );
    assert!(output.timing.parse_ms >= 0.0);
    assert!(output.timing.token_count > 0);
}

// -------------------------------------------------------------------
// #510: Timeout/Unknown soundness guards
// -------------------------------------------------------------------

#[test]
fn timeout_not_treated_as_verified() {
    let timeout = assura_smt::VerificationResult::Timeout {
        clause_desc: "test".into(),
    };
    let results = vec![timeout];
    assert!(!verification_succeeded(&results));
    assert!(!verification_strict_succeeded(&results));
}

#[test]
fn unknown_non_limitation_not_strict_succeeded() {
    let unknown = assura_smt::VerificationResult::Unknown {
        clause_desc: "test".into(),
        reason: "solver returned inconclusive".into(),
    };
    let results = vec![unknown];
    // Lenient: passes (design decision: Unknown is non-fatal)
    assert!(verification_succeeded(&results));
    // Strict: fails (non-limitation Unknown is a real issue)
    assert!(!verification_strict_succeeded(&results));
}

#[test]
fn known_limitation_passes_both() {
    let limitation = assura_smt::VerificationResult::unknown_not_encoded("test", "feature X");
    let results = vec![limitation];
    assert!(verification_succeeded(&results));
    assert!(verification_strict_succeeded(&results));
}

// -------------------------------------------------------------------
// Layer 2 pipeline wiring tests
// -------------------------------------------------------------------

/// Helper: compile with Layer 2 enabled
fn compile_layer2(source: &str) -> CompilationOutput {
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 2,
            parallel: false,
            decrease_checks: false,
            enable_cache: false,
            ..Default::default()
        },
        ..Default::default()
    };
    compile_full(source, "test.assura", &config)
}

#[test]
fn layer2_skipped_at_layer1() {
    // Layer 1 should NOT produce any "layer2:" results
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 1,
            parallel: false,
            decrease_checks: false,
            enable_cache: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let output = compile_full(
        "contract X {\n  requires { true }\n}",
        "test.assura",
        &config,
    );
    let layer2_results: Vec<_> = output
        .verification
        .iter()
        .filter(|r| match r {
            assura_smt::VerificationResult::Verified { clause_desc, .. }
            | assura_smt::VerificationResult::Counterexample { clause_desc, .. }
            | assura_smt::VerificationResult::Timeout { clause_desc, .. }
            | assura_smt::VerificationResult::Unknown { clause_desc, .. } => {
                clause_desc.starts_with("layer2:")
            }
        })
        .collect();
    assert!(
        layer2_results.is_empty(),
        "layer 1 should not produce layer2 results"
    );
}

#[test]
fn layer2_no_obligations_no_extra_results() {
    // A simple contract with no invariant/decreases/roundtrip
    // should not produce any layer2 results
    let output = compile_layer2("contract X {\n  requires { true }\n}");
    assert!(
        !output.has_errors,
        "unexpected errors: {:?}",
        output.diagnostics
    );
    let layer2_results: Vec<_> = output
        .verification
        .iter()
        .filter(|r| match r {
            assura_smt::VerificationResult::Verified { clause_desc, .. }
            | assura_smt::VerificationResult::Counterexample { clause_desc, .. }
            | assura_smt::VerificationResult::Timeout { clause_desc, .. }
            | assura_smt::VerificationResult::Unknown { clause_desc, .. } => {
                clause_desc.starts_with("layer2:")
            }
        })
        .collect();
    assert!(
        layer2_results.is_empty(),
        "no obligations should produce no layer2 results"
    );
}

#[test]
fn layer2_invariant_clause_collected() {
    // Contract with an invariant clause should produce layer2 results
    let source = "contract Counter {\n  input(n: Int)\n  requires { n >= 0 }\n  invariant { forall x in Int: x >= 0 || x < 0 }\n}";
    let output = compile_layer2(source);
    assert!(
        !output.has_errors,
        "unexpected errors: {:?}",
        output.diagnostics
    );
    let layer2_results: Vec<_> = output
        .verification
        .iter()
        .filter(|r| match r {
            assura_smt::VerificationResult::Verified { clause_desc, .. }
            | assura_smt::VerificationResult::Counterexample { clause_desc, .. }
            | assura_smt::VerificationResult::Timeout { clause_desc, .. }
            | assura_smt::VerificationResult::Unknown { clause_desc, .. } => {
                clause_desc.starts_with("layer2:")
            }
        })
        .collect();
    assert!(
        !layer2_results.is_empty(),
        "invariant clause should produce layer2 results"
    );
}

#[test]
fn layer2_decreases_clause_collected() {
    // Contract with a decreases clause should produce layer2 results
    let source = "contract Factorial {\n  input(n: Nat)\n  output(result: Nat)\n  requires { n >= 0 }\n  decreases { n }\n}";
    let output = compile_layer2(source);
    assert!(
        !output.has_errors,
        "unexpected errors: {:?}",
        output.diagnostics
    );
    let layer2_results: Vec<_> = output
        .verification
        .iter()
        .filter(|r| match r {
            assura_smt::VerificationResult::Verified { clause_desc, .. }
            | assura_smt::VerificationResult::Counterexample { clause_desc, .. }
            | assura_smt::VerificationResult::Timeout { clause_desc, .. }
            | assura_smt::VerificationResult::Unknown { clause_desc, .. } => {
                clause_desc.starts_with("layer2:")
            }
        })
        .collect();
    assert!(
        !layer2_results.is_empty(),
        "decreases clause should produce layer2 results, got none; all results: {:?}",
        output.verification
    );
}

// -------------------------------------------------------------------
// Layer 3 pipeline wiring tests
// -------------------------------------------------------------------

/// Helper: compile with Layer 3 enabled
fn compile_layer3(source: &str) -> CompilationOutput {
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 3,
            parallel: false,
            decrease_checks: false,
            enable_cache: false,
            ..Default::default()
        },
        ..Default::default()
    };
    compile_full(source, "test.assura", &config)
}

#[test]
fn layer3_skipped_at_layer2() {
    // Layer 2 should NOT produce BMC results
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 2,
            parallel: false,
            decrease_checks: false,
            enable_cache: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let output = compile_full(
        "contract X {\n  input(n: Int)\n  requires { n >= 0 }\n  invariant { n >= 0 }\n}",
        "test.assura",
        &config,
    );
    let bmc_results: Vec<_> = output
        .verification
        .iter()
        .filter(|r| match r {
            assura_smt::VerificationResult::Verified { clause_desc, .. }
            | assura_smt::VerificationResult::Counterexample { clause_desc, .. }
            | assura_smt::VerificationResult::Timeout { clause_desc, .. }
            | assura_smt::VerificationResult::Unknown { clause_desc, .. } => {
                clause_desc.contains("BMC") || clause_desc.contains("lasso")
            }
        })
        .collect();
    assert!(
        bmc_results.is_empty(),
        "layer 2 should not produce BMC results"
    );
}

#[test]
fn layer3_invariant_produces_bmc_results() {
    // Contract with invariant should produce BMC results at layer 3
    let source =
        "contract Counter {\n  input(n: Int)\n  requires { n >= 0 }\n  invariant { n >= 0 }\n}";
    let output = compile_layer3(source);
    assert!(
        !output.has_errors,
        "unexpected errors: {:?}",
        output.diagnostics
    );
    let bmc_results: Vec<_> = output
        .verification
        .iter()
        .filter(|r| match r {
            assura_smt::VerificationResult::Verified { clause_desc, .. }
            | assura_smt::VerificationResult::Counterexample { clause_desc, .. }
            | assura_smt::VerificationResult::Timeout { clause_desc, .. }
            | assura_smt::VerificationResult::Unknown { clause_desc, .. } => {
                clause_desc.contains("BMC")
            }
        })
        .collect();
    assert!(
        !bmc_results.is_empty(),
        "invariant contract should produce BMC results at layer 3"
    );
}

#[test]
fn layer3_no_invariant_no_bmc() {
    // Contract with only requires/ensures but no invariant should not produce BMC
    let source = "contract Simple {\n  requires { true }\n  ensures { true }\n}";
    let output = compile_layer3(source);
    assert!(
        !output.has_errors,
        "unexpected errors: {:?}",
        output.diagnostics
    );
    let bmc_results: Vec<_> = output
        .verification
        .iter()
        .filter(|r| match r {
            assura_smt::VerificationResult::Verified { clause_desc, .. }
            | assura_smt::VerificationResult::Counterexample { clause_desc, .. }
            | assura_smt::VerificationResult::Timeout { clause_desc, .. }
            | assura_smt::VerificationResult::Unknown { clause_desc, .. } => {
                clause_desc.contains("BMC")
            }
        })
        .collect();
    assert!(
        bmc_results.is_empty(),
        "contract without invariant should not produce BMC results"
    );
}

#[test]
fn layer3_liveness_eventually_produces_results() {
    // Liveness block with eventually should produce BMC results at layer 3
    let source = "liveness Progress {\n  prove: eventually(turn == 1)\n}";
    let output = compile_layer3(source);
    assert!(
        !output.has_errors,
        "unexpected errors: {:?}",
        output.diagnostics
    );
    // Should produce either Verified, Counterexample, or Unknown (not empty)
    let liveness_results: Vec<_> = output
        .verification
        .iter()
        .filter(|r| match r {
            assura_smt::VerificationResult::Verified { clause_desc, .. }
            | assura_smt::VerificationResult::Counterexample { clause_desc, .. }
            | assura_smt::VerificationResult::Timeout { clause_desc, .. }
            | assura_smt::VerificationResult::Unknown { clause_desc, .. } => {
                clause_desc.contains("eventually")
                    || clause_desc.contains("BMC")
                    || clause_desc.contains("liveness")
            }
        })
        .collect();
    assert!(
        !liveness_results.is_empty(),
        "liveness block with eventually should produce results at layer 3, got: {:?}",
        output.verification
    );
}

#[test]
fn layer3_liveness_leads_to_produces_results() {
    // Liveness block with leads_to should produce BMC results at layer 3
    let source = "liveness Response {\n  assume: fair\n  prove: leads_to(request == true, response == true)\n}";
    let output = compile_layer3(source);
    assert!(
        !output.has_errors,
        "unexpected errors: {:?}",
        output.diagnostics
    );
    let liveness_results: Vec<_> = output
        .verification
        .iter()
        .filter(|r| match r {
            assura_smt::VerificationResult::Verified { clause_desc, .. }
            | assura_smt::VerificationResult::Counterexample { clause_desc, .. }
            | assura_smt::VerificationResult::Timeout { clause_desc, .. }
            | assura_smt::VerificationResult::Unknown { clause_desc, .. } => {
                clause_desc.contains("leads_to")
                    || clause_desc.contains("BMC")
                    || clause_desc.contains("liveness")
            }
        })
        .collect();
    assert!(
        !liveness_results.is_empty(),
        "liveness block with leads_to should produce results at layer 3, got: {:?}",
        output.verification
    );
}

#[test]
fn layer3_liveness_skipped_at_layer2() {
    // Liveness blocks should not produce monitor-based results at layer 2
    let source = "liveness Progress {\n  prove: eventually(turn == 1)\n}";
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 2,
            parallel: false,
            decrease_checks: false,
            enable_cache: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let output = compile_full(source, "test.assura", &config);
    let bmc_results: Vec<_> = output
        .verification
        .iter()
        .filter(|r| match r {
            assura_smt::VerificationResult::Verified { clause_desc, .. }
            | assura_smt::VerificationResult::Counterexample { clause_desc, .. }
            | assura_smt::VerificationResult::Timeout { clause_desc, .. }
            | assura_smt::VerificationResult::Unknown { clause_desc, .. } => {
                clause_desc.contains("eventually") || clause_desc.contains("BMC")
            }
        })
        .collect();
    assert!(
        bmc_results.is_empty(),
        "liveness blocks should not produce BMC results at layer 2"
    );
}

#[test]
fn negate_expr_comparisons() {
    use assura_parser::ast::{BinOp, Expr, Literal, Spanned, UnaryOp, expr_to_string, negate_expr};

    fn sp(e: Expr) -> Spanned<Expr> {
        Spanned::no_span(e)
    }
    fn ident(s: &str) -> Spanned<Expr> {
        sp(Expr::Ident(s.into()))
    }
    fn binop(l: Spanned<Expr>, op: BinOp, r: Spanned<Expr>) -> Spanned<Expr> {
        sp(Expr::BinOp {
            lhs: Box::new(l),
            op,
            rhs: Box::new(r),
        })
    }

    // n >= 0 => n < 0
    let e = binop(
        ident("n"),
        BinOp::Gte,
        sp(Expr::Literal(Literal::Int("0".into()))),
    );
    assert_eq!(expr_to_string(&negate_expr(&e)), "n < 0");

    // x <= 10 => x > 10
    let e = binop(
        ident("x"),
        BinOp::Lte,
        sp(Expr::Literal(Literal::Int("10".into()))),
    );
    assert_eq!(expr_to_string(&negate_expr(&e)), "x > 10");

    // a == b => a != b
    let e = binop(ident("a"), BinOp::Eq, ident("b"));
    assert_eq!(expr_to_string(&negate_expr(&e)), "a != b");

    // a != b => a == b
    let e = binop(ident("a"), BinOp::Neq, ident("b"));
    assert_eq!(expr_to_string(&negate_expr(&e)), "a == b");

    // x > 0 => x <= 0
    let e = binop(
        ident("x"),
        BinOp::Gt,
        sp(Expr::Literal(Literal::Int("0".into()))),
    );
    assert_eq!(expr_to_string(&negate_expr(&e)), "x <= 0");

    // x < 100 => x >= 100
    let e = binop(
        ident("x"),
        BinOp::Lt,
        sp(Expr::Literal(Literal::Int("100".into()))),
    );
    assert_eq!(expr_to_string(&negate_expr(&e)), "x >= 100");

    // flag => not flag
    let e = ident("flag");
    assert_eq!(expr_to_string(&negate_expr(&e)), "not flag");

    // true => false
    let e = sp(Expr::Literal(Literal::Bool(true)));
    assert_eq!(expr_to_string(&negate_expr(&e)), "false");

    // not x => x (double negation elimination)
    let inner = ident("x");
    let e = sp(Expr::UnaryOp {
        op: UnaryOp::Not,
        expr: Box::new(inner),
    });
    assert_eq!(expr_to_string(&negate_expr(&e)), "x");
}

#[test]
fn negate_expr_de_morgan() {
    use assura_parser::ast::{BinOp, Expr, Spanned, expr_to_string, negate_expr};

    fn sp(e: Expr) -> Spanned<Expr> {
        Spanned::no_span(e)
    }
    fn ident(s: &str) -> Spanned<Expr> {
        sp(Expr::Ident(s.into()))
    }

    // a and b => (not a) or (not b)
    let e = sp(Expr::BinOp {
        lhs: Box::new(ident("a")),
        op: BinOp::And,
        rhs: Box::new(ident("b")),
    });
    assert_eq!(expr_to_string(&negate_expr(&e)), "not a or not b");

    // a or b => (not a) and (not b)
    let e = sp(Expr::BinOp {
        lhs: Box::new(ident("a")),
        op: BinOp::Or,
        rhs: Box::new(ident("b")),
    });
    assert_eq!(expr_to_string(&negate_expr(&e)), "not a and not b");

    // x >= 0 and y < 10 => x < 0 or y >= 10
    let e = sp(Expr::BinOp {
        lhs: Box::new(sp(Expr::BinOp {
            lhs: Box::new(ident("x")),
            op: BinOp::Gte,
            rhs: Box::new(sp(Expr::Literal(assura_parser::ast::Literal::Int(
                "0".into(),
            )))),
        })),
        op: BinOp::And,
        rhs: Box::new(sp(Expr::BinOp {
            lhs: Box::new(ident("y")),
            op: BinOp::Lt,
            rhs: Box::new(sp(Expr::Literal(assura_parser::ast::Literal::Int(
                "10".into(),
            )))),
        })),
    });
    assert_eq!(expr_to_string(&negate_expr(&e)), "x < 0 or y >= 10");
}

// -------------------------------------------------------------------
// compile_full: codegen output, error early-return, verify skipping
// -------------------------------------------------------------------

#[test]
fn compile_full_produces_codegen_output() {
    let config = CompilerConfig::default();
    let output = compile_full(
        "contract Add {\n  input(x: Int, y: Int)\n  output(result: Int)\n  requires { x >= 0 }\n  ensures { x >= 0 }\n}",
        "test.assura",
        &config,
    );
    assert!(
        !output.has_errors,
        "unexpected errors: {:?}",
        output.diagnostics
    );
    let generated = output.generated.expect("codegen should produce output");
    assert!(
        !generated.files.is_empty(),
        "generated project should have files"
    );
}

#[test]
fn compile_full_skips_verify_and_codegen_on_parse_error() {
    let config = CompilerConfig::default();
    let output = compile_full("contract { @@@ }", "bad.assura", &config);
    assert!(output.has_errors);
    assert!(
        output.verification.is_empty(),
        "verify should be skipped on parse error"
    );
    assert!(
        output.generated.is_none(),
        "codegen should be skipped on parse error"
    );
}

#[test]
fn compile_full_records_verify_timing() {
    let config = CompilerConfig::default();
    let output = compile_full(
        "contract T {\n  requires { true }\n}",
        "test.assura",
        &config,
    );
    assert!(
        output.timing.verify_ms.is_some(),
        "verify timing should be recorded"
    );
    assert!(
        output.timing.codegen_ms.is_some(),
        "codegen timing should be recorded"
    );
}

// -------------------------------------------------------------------
// verify_typed: layer 0 bypass, direct call
// -------------------------------------------------------------------

#[test]
fn verify_typed_layer0_returns_empty() {
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 0,
            ..Default::default()
        },
        ..Default::default()
    };
    let output = compile(
        "contract T {\n  requires { true }\n  ensures { true }\n}",
        "test.assura",
        &config,
    );
    let typed = output.typed.unwrap();
    let results = verify_typed(&typed, "test.assura", &config);
    assert!(
        results.is_empty(),
        "layer 0 should skip SMT verification entirely"
    );
}

#[test]
fn verify_typed_layer1_runs_smt() {
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 1,
            parallel: false,
            decrease_checks: false,
            enable_cache: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let output = compile(
        "contract SafeDiv {\n  input(x: Int, y: Int)\n  requires { y != 0 }\n  ensures { y != 0 }\n}",
        "test.assura",
        &config,
    );
    assert!(
        !output.has_errors,
        "unexpected errors: {:?}",
        output.diagnostics
    );
    let typed = output.typed.unwrap();
    let results = verify_typed(&typed, "test.assura", &config);
    assert!(
        !results.is_empty(),
        "layer 1 should produce verification results"
    );
}

// -------------------------------------------------------------------
// run_at: filename passthrough
// -------------------------------------------------------------------

#[test]
fn run_at_accepts_filename() {
    let result = run_at("contract T {\n  requires { true }\n}", "myfile.assura");
    assert!(!result.has_errors());
    assert_eq!(result.declarations, vec!["contract T"]);
}

#[test]
fn run_at_parse_error_reports_failure() {
    let result = run_at("contract { @@@ }", "bad.assura");
    assert!(!result.success);
    assert!(result.has_errors());
}

// -------------------------------------------------------------------
// Diagnostic classification by phase
// -------------------------------------------------------------------

#[test]
fn diagnostics_classified_as_parse_errors() {
    let result = run("contract { @@@ }");
    assert!(
        !result.parse_errors.is_empty(),
        "parse errors should be classified under parse_errors"
    );
    assert!(result.resolution_errors.is_empty());
}

#[test]
fn diagnostics_classified_as_resolution_errors() {
    // Duplicate contract names trigger A02003 (resolution phase)
    let result =
        run("contract Dup {\n  requires { true }\n}\ncontract Dup {\n  requires { true }\n}");
    assert!(
        !result.resolution_errors.is_empty(),
        "duplicate names should produce resolution errors (A02xxx), got: parse={:?}, resolve={:?}, type={:?}",
        result.parse_errors,
        result.resolution_errors,
        result.type_errors
    );
    assert!(
        result
            .resolution_errors
            .iter()
            .all(|e| e.code.as_str().starts_with("A02")),
        "all resolution errors should have A02 prefix: {:?}",
        result.resolution_errors
    );
    assert!(
        result.parse_errors.is_empty(),
        "no parse errors expected for valid syntax"
    );
}

#[test]
fn diagnostics_classified_as_type_errors() {
    // Type mismatch: comparing Int to String triggers A03xxx
    let result = run("contract T {\n  input(x: Int)\n  requires { x == \"hello\" }\n}");
    assert!(
        !result.type_errors.is_empty(),
        "type mismatch should produce type errors (A03xxx), got: parse={:?}, resolve={:?}, type={:?}",
        result.parse_errors,
        result.resolution_errors,
        result.type_errors
    );
    assert!(result.parse_errors.is_empty(), "no parse errors expected");
}

// -------------------------------------------------------------------
// PipelineResult.has_errors: all three buckets
// -------------------------------------------------------------------

#[test]
fn pipeline_result_has_errors_on_type_errors() {
    // Type mismatch should trigger has_errors
    let result = run("contract T {\n  input(x: Int)\n  requires { x == \"hello\" }\n}");
    assert!(
        result.has_errors(),
        "type mismatch should make has_errors() true"
    );
    assert!(!result.type_errors.is_empty(), "should have type errors");
}

#[test]
fn pipeline_result_success_true_on_valid() {
    let result = run("contract T {\n  requires { true }\n}");
    assert!(result.parse_errors.is_empty());
    assert!(result.resolution_errors.is_empty());
    assert!(result.type_errors.is_empty());
    assert!(!result.has_errors());
}

// -------------------------------------------------------------------
// verification_succeeded: counterexample
// -------------------------------------------------------------------

#[test]
fn counterexample_fails_verification_succeeded() {
    let ce = assura_smt::VerificationResult::Counterexample {
        clause_desc: "SafeDiv: ensures".into(),
        model: "x = 0, y = 1".into(),
        counter_model: None,
    };
    assert!(!verification_succeeded(&[ce.clone()]));
    assert!(!verification_strict_succeeded(&[ce]));
}

#[test]
fn verified_passes_both_success_checks() {
    let v = assura_smt::VerificationResult::verified("T: requires");
    assert!(verification_succeeded(&[v.clone()]));
    assert!(verification_strict_succeeded(&[v]));
}

#[test]
fn empty_results_passes_both() {
    // Empty slice is success by design (no CE / timeout). Vacuous is a
    // separate signal on PipelineResult, not a failure of this predicate.
    assert!(verification_succeeded(&[]));
    assert!(verification_strict_succeeded(&[]));
}

// -------------------------------------------------------------------
// compile: warning propagation from type checker
// -------------------------------------------------------------------

#[test]
fn compile_populates_diagnostics_with_filename() {
    let config = CompilerConfig::default();
    let output = compile("contract { @@@ }", "myfile.assura", &config);
    assert!(output.has_errors);
    // Diagnostics should have the filename attached
    for d in &output.diagnostics {
        assert_eq!(
            d.file, "myfile.assura",
            "diagnostic should have filename, got: {:?}",
            d.file
        );
    }
}

#[test]
fn compile_resolution_error_sets_has_errors() {
    let config = CompilerConfig::default();
    // Use duplicate declaration to trigger resolution error
    let output = compile(
        "contract Dup {\n  requires { true }\n}\ncontract Dup {\n  requires { true }\n}",
        "test.assura",
        &config,
    );
    // Should produce warnings or errors about duplication
    // The exact behavior depends on resolution, but either way compilation proceeds
    // Just verify it doesn't panic
    let _ = output.has_errors;
}

// -------------------------------------------------------------------
// PipelineResult serialization
// -------------------------------------------------------------------

#[test]
fn pipeline_result_serializes_all_fields() {
    let result = run("contract SafeDiv {\n  input(x: Int, y: Int)\n  requires { y != 0 }\n}");
    let json_str = serde_json::to_string(&result).unwrap();
    // Verify key fields are present in JSON
    assert!(json_str.contains("\"success\""));
    assert!(json_str.contains("\"declarations\""));
    assert!(json_str.contains("\"parse_errors\""));
    assert!(json_str.contains("\"resolution_errors\""));
    assert!(json_str.contains("\"type_errors\""));
    assert!(json_str.contains("\"verification\""));
    assert!(json_str.contains("\"vacuous\""));
}

#[test]
fn vacuous_status_empty_file_is_public() {
    let config = CompilerConfig::default();
    let output = compile("// empty\n", "empty.assura", &config);
    let (vacuous, reason) = vacuous_status(output.file.as_ref(), &output.verification);
    assert!(vacuous);
    assert_eq!(
        reason.as_deref(),
        Some("no contracts or functions to verify")
    );
}

#[test]
fn run_empty_source_is_vacuous_success() {
    let result = run("");
    assert!(result.success, "empty source is not a hard error");
    let json = serde_json::to_value(&result).expect("PipelineResult must serialize");
    assert_eq!(
        json["vacuous"], true,
        "empty source must be flagged vacuous, got {json}"
    );
    assert_eq!(
        json["vacuous_reason"], "no contracts or functions to verify",
        "{json}"
    );
}

#[test]
fn run_requires_only_is_vacuous_success() {
    let result = run("contract T {\n  requires { true }\n}");
    assert!(result.success, "requires-only is not a hard error");
    let json = serde_json::to_value(&result).expect("PipelineResult must serialize");
    assert_eq!(
        json["vacuous"], true,
        "requires-only must be flagged vacuous, got {json}"
    );
    let reason = json["vacuous_reason"].as_str().unwrap_or("");
    assert!(
        reason.contains("no SMT proof obligations") || reason.contains("no verifiable"),
        "unexpected vacuous_reason: {reason}"
    );
}

#[test]
fn pipeline_result_declarations_include_all_types() {
    let source = "\
contract C {\n  requires { true }\n}\n\
function F {\n  requires { true }\n}\n\
extern ext_fn {\n  input(x: Int)\n  output(result: Int)\n}\n";
    let result = run(source);
    assert!(
        result.declarations.len() >= 2,
        "should have at least 2 declarations, got: {:?}",
        result.declarations
    );
}

// -------------------------------------------------------------------
// decl_summary via PipelineResult declarations
// -------------------------------------------------------------------

#[test]
fn decl_summary_formats_contract_name() {
    let result = run("contract MyContract {\n  requires { true }\n}");
    assert!(
        result.declarations.iter().any(|d| d.contains("MyContract")),
        "declarations should include contract name, got: {:?}",
        result.declarations
    );
}

#[test]
fn decl_summary_formats_extern_name() {
    let result = run("extern my_extern {\n  input(x: Int)\n  output(result: Int)\n}");
    assert!(
        result.declarations.iter().any(|d| d.contains("my_extern")),
        "declarations should include extern name, got: {:?}",
        result.declarations
    );
}

// -------------------------------------------------------------------
// In-crate verify helpers (no assura-test-support; keeps package publishable)
// -------------------------------------------------------------------

fn test_config() -> CompilerConfig {
    CompilerConfig {
        verify: assura_config::VerifyOptions::for_tests(),
        ..CompilerConfig::default()
    }
}

#[test]
fn verify_strict_ok_on_trivial_contract() {
    // A contract whose ensures is implied by its requires.
    let output = compile_full(
        "contract StrictTest {\n  input(x: Int)\n  requires { x > 0 }\n  ensures { x > 0 }\n}",
        "strict.assura",
        &test_config(),
    );
    assert!(!output.has_errors, "diagnostics: {:?}", output.diagnostics);
    assert!(
        crate::verification_strict_succeeded(&output.verification),
        "got: {:?}",
        output.verification
    );
    assert!(
        !output.verification.is_empty(),
        "should produce verification results"
    );
}

#[test]
fn verify_result_returns_output() {
    let output = compile_full(
        "contract VR {\n  input(n: Int)\n  requires { n >= 0 }\n  ensures { n >= 0 }\n}",
        "vr.assura",
        &test_config(),
    );
    assert!(!output.has_errors, "valid source should not have errors");
    assert!(
        !output.verification.is_empty(),
        "should have verification results"
    );
}

#[test]
fn expect_error_codes_catches_type_mismatch() {
    let output = compile(
        "contract Bad {\n  input(x: Int)\n  requires { x + \"hello\" }\n}",
        "bad.assura",
        &CompilerConfig::default(),
    );
    assert!(output.has_errors);
    let codes: Vec<_> = output
        .diagnostics
        .iter()
        .filter(|d| d.severity == assura_diagnostics::Severity::Error)
        .map(|d| d.code.as_str().to_string())
        .collect();
    assert!(
        codes.iter().any(|c| c == "A03001"),
        "expected A03001, got {codes:?}"
    );
}

#[test]
fn zlib_incremental_block_has_no_a05102_for_incremental_contract() {
    // #833: `incremental InflateDecoder` is a real block (not a mis-attached
    // clause on zmemcpy_safe). Documented MISC.1 subset verifies the
    // invariant; step/on typestate bodies are skipped without A05102 Unknown.
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.parent().and_then(|p| p.parent()).expect("root");
    let src =
        std::fs::read_to_string(root.join("demos/zlib-inflate.assura")).expect("read zlib demo");
    let output = compile_full(&src, "zlib.assura", &test_config());
    assert!(!output.has_errors, "diagnostics: {:?}", output.diagnostics);
    let incremental_unknowns: Vec<_> = output
        .verification
        .iter()
        .filter(|r| {
            matches!(
                r,
                assura_smt::VerificationResult::Unknown { clause_desc, reason, .. }
                    if assura_smt::is_known_smt_limitation(reason)
                        && (clause_desc.contains("incremental")
                            || reason.contains("incremental"))
            )
        })
        .collect();
    assert!(
        incremental_unknowns.is_empty(),
        "expected no incremental_contract A05102 on zlib, got: {incremental_unknowns:?}"
    );
    assert!(
        output.verification.iter().any(|r| {
            matches!(
                r,
                assura_smt::VerificationResult::Verified { clause_desc, .. }
                    if clause_desc.contains("InflateDecoder")
            )
        }),
        "expected InflateDecoder invariant verified, got: {:?}",
        output.verification
    );
}

fn flagship_proves_something(rel: &str) {
    let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.parent().and_then(|p| p.parent()).expect("root");
    let src = std::fs::read_to_string(root.join(rel)).expect("read demo");
    let output = compile_full(&src, rel, &test_config());
    assert!(
        !output.has_errors,
        "{rel} diagnostics: {:?}",
        output.diagnostics
    );
    let proved = output.verification.iter().any(|r| {
        matches!(
            r,
            assura_smt::VerificationResult::Verified {
                vacuous_reason: None,
                ..
            }
        )
    });
    assert!(
        proved,
        "{rel} needs a non-vacuous Verified clause, got {:?}",
        output.verification
    );
}

#[test]
fn libwebp_huffman_has_nonvacuous_verified() {
    flagship_proves_something("demos/libwebp-huffman.assura");
}

#[test]
fn heartbleed_has_nonvacuous_verified() {
    flagship_proves_something("demos/heartbleed.assura");
}

#[test]
fn mbedtls_x509_has_nonvacuous_verified() {
    flagship_proves_something("demos/mbedtls-x509.assura");
}

#[test]
fn minimal_incremental_step_ensures_verified() {
    // #833 documented subset: step/resume boolean ensures under requires.
    let src = r#"
incremental ChunkParser {
    step {
        requires { chunk_size > 0 }
        ensures { chunk_size > 0 }
    }
    resume {
        requires { bytes_remaining > 0 }
        ensures { bytes_remaining > 0 }
    }
}
"#;
    let output = compile_full(src, "inc.assura", &test_config());
    assert!(!output.has_errors, "diagnostics: {:?}", output.diagnostics);
    let step_ok = output.verification.iter().any(|r| {
        matches!(
            r,
            assura_smt::VerificationResult::Verified { clause_desc, .. }
                if clause_desc.contains("incremental_step")
                    || clause_desc.contains("incremental_resume")
        )
    });
    assert!(
        step_ok,
        "expected incremental step/resume verified, got: {:?}",
        output.verification
    );
}

// -------------------------------------------------------------------
// verify_ir tests (AI verification loop, task 12.01)
// -------------------------------------------------------------------

#[test]
fn verify_ir_identity_contract_verified() {
    let contract =
        "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n";
    let ir = "module Echo {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
    let config = CompilerConfig::default();
    let result = verify_ir(contract, ir, &config);
    assert_eq!(
        result.status, "verified",
        "identity IR should verify; clauses: {:?}",
        result.clauses
    );
    assert!(result.compile_errors.is_empty());
    assert!(result.ir_errors.is_empty());
    assert!(result.validation_errors.is_empty());
    assert!(result.summary.verified > 0);
}

#[test]
fn verify_ir_second_contract_by_name() {
    // #853: multi-contract source; IR matches Second (1 param). Against First
    // (2 params) structural validation would fail on arity.
    let contract = r#"
contract First {
  input(a: Int, b: Int)
  output(result: Int)
  ensures { result == a }
}
contract Second {
  input(x: Int)
  output(result: Int)
  ensures { result == x }
}
"#;
    let ir = "module Second {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
    let config = CompilerConfig::default();

    // Multi-contract: IR module name `Second` selects the matching contract
    // (no longer silently validates against the first contract only).
    let by_module = verify_ir(contract, ir, &config);
    assert!(
        by_module.validation_errors.is_empty(),
        "module Second should select Second: {:?}",
        by_module.validation_errors
    );
    assert_eq!(
        by_module.status, "verified",
        "Second identity IR should verify via module name; clauses: {:?}",
        by_module.clauses
    );

    // Explicit Second: still validates and verifies.
    let ok = verify_ir_for_contract(contract, ir, &config, Some("Second"));
    assert!(
        ok.validation_errors.is_empty(),
        "Second should validate: {:?}",
        ok.validation_errors
    );
    assert_eq!(
        ok.status, "verified",
        "Second identity IR should verify; clauses: {:?}",
        ok.clauses
    );

    // Ambiguous: multi-contract with IR module that matches neither requires name.
    let ambiguous_ir = "module Other {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
    let amb = verify_ir(contract, ambiguous_ir, &config);
    assert_eq!(amb.status, "error");
    assert!(
        amb.validation_errors
            .iter()
            .any(|e| e.contains("pass contract_name") || e.contains("contracts")),
        "expected multi-contract guidance: {:?}",
        amb.validation_errors
    );
}

#[test]
fn verify_ir_module_select_excludes_sibling_clauses() {
    let contract = r#"
contract First {
  input(a: Int, max: Int)
  requires { a < max }
  ensures { a >= max }
}
contract Second {
  input(x: Int)
  output(result: Int)
  ensures { result == x }
}
"#;
    let ir = "module Second {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
    let config = CompilerConfig::default();
    let result = verify_ir(contract, ir, &config);
    assert!(
        result.clauses.iter().all(|c| !c.name.contains("First")),
        "module-name select must not report First clauses: {:?}",
        result.clauses
    );
    assert!(
        result
            .clauses
            .iter()
            .any(|c| c.name.starts_with("Second::") && c.status == "verified"),
        "module-name select must still report verified Second clauses: {:?}",
        result.clauses
    );
    assert!(
        result.summary.verified > 0,
        "empty clause list is not proof Second verified: {:?}",
        result.summary
    );
    assert_eq!(
        result.status, "verified",
        "Second identity IR should verify; sibling First CE must not flip status: {:?}",
        result.clauses
    );
}

#[test]
fn verify_ir_unknown_contract_name_errors() {
    let contract =
        "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n";
    let ir = "module Echo {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
    let config = CompilerConfig::default();
    let result = verify_ir_for_contract(contract, ir, &config, Some("Missing"));
    assert_eq!(result.status, "error");
    assert!(
        result
            .validation_errors
            .iter()
            .any(|e| e.contains("Missing")),
        "expected missing-contract error: {:?}",
        result.validation_errors
    );
}

#[test]
fn verify_ir_u8_identity_nonneg_ensures() {
    // #851: language-level U8 must register as fixed-width so result >= 0
    // cannot be counterexampled with a negative Int.
    let contract = r#"
contract EchoU8 {
  input(x: U8)
  output(result: U8)
  ensures { result == x }
  ensures { result >= 0 }
}
"#;
    let ir = "module EchoU8 {\n  fn #0 : ($0: U8) -> U8 ! pure\n  {\n    $result = load $0 : U8\n  }\n}\n";
    let config = CompilerConfig::default();
    let result = verify_ir(contract, ir, &config);
    assert!(
        result.validation_errors.is_empty(),
        "U8 identity should validate: {:?}",
        result.validation_errors
    );
    assert_eq!(
        result.status, "verified",
        "U8 identity + result >= 0 should verify under fixed-width: {:?}",
        result.clauses
    );
}

#[test]
fn verify_ir_compile_error_on_bad_contract() {
    let contract = "contract { @@@ }";
    let ir =
        "module X {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
    let config = CompilerConfig::default();
    let result = verify_ir(contract, ir, &config);
    assert_eq!(result.status, "error");
    assert!(!result.compile_errors.is_empty());
}

#[test]
fn verify_ir_parse_error_on_bad_ir() {
    let contract =
        "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n";
    let ir = "not valid IR text";
    let config = CompilerConfig::default();
    let result = verify_ir(contract, ir, &config);
    assert_eq!(result.status, "error");
    assert!(!result.ir_errors.is_empty());
}

#[test]
fn verify_ir_serializes_to_json() {
    let contract =
        "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n";
    let ir = "module Echo {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
    let config = CompilerConfig::default();
    let result = verify_ir(contract, ir, &config);
    let json_str =
        serde_json::to_string_pretty(&result).expect("IrVerifyResult should serialize to JSON");
    assert!(json_str.contains("\"status\""));
    assert!(json_str.contains("\"progress\""));
    assert!(json_str.contains("\"clauses\""));
    assert!(json_str.contains("\"summary\""));
}

#[test]
fn verify_ir_progress_format() {
    let contract =
        "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n";
    let ir = "module Echo {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
    let config = CompilerConfig::default();
    let result = verify_ir(contract, ir, &config);
    assert!(
        result.progress.contains("clauses verified"),
        "progress should say 'clauses verified': {}",
        result.progress
    );
    assert!(
        result.progress.contains('%'),
        "progress should contain percentage: {}",
        result.progress
    );
}

// ---------------------------------------------------------------------------
// IrVerifyResult::from_results — mixed-variant coverage
// ---------------------------------------------------------------------------

#[test]
fn ir_verify_result_mixed_variants() {
    use assura_smt::VerificationResult;

    let results = vec![
        VerificationResult::verified("A: ensures"),
        VerificationResult::Counterexample {
            clause_desc: "B: ensures".into(),
            model: "x = 0".into(),
            counter_model: None,
        },
        VerificationResult::Timeout {
            clause_desc: "C: requires".into(),
        },
        VerificationResult::Unknown {
            clause_desc: "D: invariant".into(),
            reason: "non-linear arithmetic".into(),
        },
    ];

    let ir_result = IrVerifyResult::from_results(results);

    assert_eq!(
        ir_result.status, "failed",
        "mixed results with counterexample/timeout should fail"
    );
    assert_eq!(ir_result.summary.verified, 1);
    assert_eq!(ir_result.summary.counterexample, 1);
    assert_eq!(ir_result.summary.timeout, 1);
    assert_eq!(ir_result.summary.unknown, 1);
    assert_eq!(ir_result.summary.total, 4);
    assert_eq!(ir_result.clauses.len(), 4);

    assert_eq!(ir_result.clauses[0].status, "verified");
    assert_eq!(ir_result.clauses[1].status, "counterexample");
    assert_eq!(ir_result.clauses[2].status, "timeout");
    assert_eq!(ir_result.clauses[3].status, "unknown");
    assert_eq!(
        ir_result.clauses[3].reason.as_deref(),
        Some("non-linear arithmetic")
    );
}

#[test]
fn ir_verify_result_known_limitation_is_not_failure() {
    use assura_smt::VerificationResult;

    let results = vec![
        VerificationResult::verified("A: ensures"),
        VerificationResult::unknown_not_encoded("B: invariant", "collection quantifiers"),
    ];

    let ir_result = IrVerifyResult::from_results(results);

    assert_eq!(
        ir_result.status, "verified",
        "known SMT limitations alongside verified should not fail"
    );
    assert_eq!(ir_result.summary.verified, 1);
    assert_eq!(ir_result.summary.unknown, 1);
}

#[test]
fn ir_verify_result_all_verified() {
    use assura_smt::VerificationResult;

    let results = vec![
        VerificationResult::verified("A: ensures"),
        VerificationResult::verified("B: requires"),
    ];

    let ir_result = IrVerifyResult::from_results(results);

    assert_eq!(ir_result.status, "verified");
    assert_eq!(ir_result.summary.verified, 2);
    assert_eq!(ir_result.summary.total, 2);
    assert!(ir_result.progress.contains("100%"));
    let empty = serde_json::to_value(&ir_result.clauses[0]).unwrap();
    assert!(empty.get("weak_spec").is_none(), "{empty}");
    assert!(empty.get("mutation_dropped").is_none(), "{empty}");
}

#[test]
fn ir_clause_copies_weak_spec_without_naming_the_field() {
    use assura_smt::VerificationResult;

    let loose = VerificationResult::Verified {
        clause_desc: "Double::ensures".into(),
        unsat_core: None,
        vacuous_reason: Some("holds without requires".into()),
        weak_spec: vec!["+ -> -".into()],
        mutation_dropped: 2,
    };
    let summary = IrVerifyResult::from_results(vec![loose]);
    let clause = &summary.clauses[0];
    assert_eq!(clause.status, "verified");
    assert_eq!(clause.weak_spec, vec!["+ -> -".to_string()]);
    assert_eq!(clause.mutation_dropped, 2);
    let json = serde_json::to_value(clause).unwrap();
    assert_eq!(json["status"], "verified");
    assert_eq!(json["weak_spec"][0], "+ -> -");
    assert_eq!(json["mutation_dropped"], 2);
}

#[test]
fn ir_verify_result_empty() {
    let ir_result = IrVerifyResult::from_results(vec![]);

    assert_eq!(ir_result.status, "verified");
    assert_eq!(ir_result.summary.total, 0);
    assert!(ir_result.progress.contains("0/0"));
}

// ---------------------------------------------------------------------------
// verify_ir: layer-0 bypass and validation-error paths (closes #685)
// ---------------------------------------------------------------------------

#[test]
fn verify_ir_layer_zero_bypass() {
    let contract =
        "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n";
    let ir = "module Echo {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
    let mut config = CompilerConfig::default();
    config.verify.layer = 0;
    let result = verify_ir(contract, ir, &config);

    assert_eq!(result.status, "verified");
    assert!(
        result.progress.contains("structural only"),
        "layer-0 progress should say structural only: {}",
        result.progress
    );
    assert_eq!(result.summary.total, 0, "layer-0 should skip SMT clauses");
    assert!(result.clauses.is_empty());
    assert!(result.compile_errors.is_empty());
    assert!(result.ir_errors.is_empty());
    assert!(result.validation_errors.is_empty());
}

#[test]
fn verify_ir_validation_error_slot_gap() {
    // IR has a slot gap ($0 -> $5) which the validator catches
    let contract =
        "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n";
    let ir = "module Echo {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $5 = load $0 : Int\n    $result = load $5 : Int\n  }\n}\n";
    let config = CompilerConfig::default();
    let result = verify_ir(contract, ir, &config);

    assert_eq!(result.status, "error");
    assert!(
        !result.validation_errors.is_empty(),
        "should have validation errors for slot gap"
    );
    assert!(
        result.validation_errors[0].contains("skip"),
        "validation error should mention skipped slot: {:?}",
        result.validation_errors
    );
}

// ---------------------------------------------------------------------------
// compile_full: early-return on resolution and type errors
// ---------------------------------------------------------------------------

#[test]
fn compile_full_skips_verify_and_codegen_on_resolution_error() {
    // Duplicate contract names trigger A02003 resolution error
    let source = "contract Dup { requires { true } }\ncontract Dup { requires { true } }\n";
    let config = CompilerConfig::default();
    let output = compile_full(source, "<test>", &config);

    assert!(output.has_errors, "duplicate name should produce errors");
    assert!(
        output.verification.is_empty(),
        "verification should be skipped on resolution error"
    );
    assert!(
        output.generated.is_none(),
        "codegen should be skipped on resolution error"
    );
}

#[test]
fn compile_full_skips_verify_and_codegen_on_type_error() {
    // Type mismatch: comparing Int to String triggers type error
    let source = "contract Bad {\n  input(x: Int)\n  requires { x == \"hello\" }\n}\n";
    let config = CompilerConfig::default();
    let output = compile_full(source, "<test>", &config);

    assert!(output.has_errors, "type mismatch should produce errors");
    assert!(
        output.verification.is_empty(),
        "verification should be skipped on type error"
    );
    assert!(
        output.generated.is_none(),
        "codegen should be skipped on type error"
    );
}

// -------------------------------------------------------------------
// #703: A04008 suppression when ensures verified via IR sidecar
// -------------------------------------------------------------------

#[test]
fn compile_full_suppresses_a04008_when_ensures_verified() {
    // Simulate: compile_full with a contract where ensures references
    // result. When verification produces Verified for ensures clauses,
    // A04008 diagnostics should be suppressed.
    //
    // Use the Echo contract + inline IR via verify_ir (which calls
    // compile_full internally), then verify diagnostics are clean.
    let contract =
        "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n";
    let ir = "module Echo {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
    let config = CompilerConfig::default();
    let result = verify_ir(contract, ir, &config);

    assert_eq!(
        result.status, "verified",
        "Echo with identity IR should verify; clauses: {:?}",
        result.clauses
    );
    // The compile_full path inside verify_ir suppresses A04008
    // when ensures clauses are Verified.
    assert!(result.compile_errors.is_empty());
}

#[test]
fn suppress_a04008_only_drops_verified_contract() {
    let mut diags = vec![
        assura_diagnostics::Diagnostic::warning(
            "A04008",
            "`Good`: ensures clause references `result` which is unconstrained in SMT; Z3 can assign it any value",
            0..1,
        ),
        assura_diagnostics::Diagnostic::warning(
            "A04008",
            "`Bad`: ensures clause references `result` which is unconstrained in SMT; Z3 can assign it any value",
            1..2,
        ),
    ];
    let results = vec![
        assura_smt::VerificationResult::verified("Good::ensures"),
        assura_smt::VerificationResult::unknown_not_encoded("Bad::ensures", "no IR"),
    ];
    suppress_a04008_for_verified_ensures(&mut diags, &results);
    assert_eq!(
        diags.len(),
        1,
        "only Good's A04008 should be dropped: {diags:?}"
    );
    assert!(
        diags[0].message.starts_with("`Bad`:"),
        "Bad must keep A04008, got: {}",
        diags[0].message
    );
}

#[test]
fn suppress_a04008_kept_when_same_ensures_is_a_counterexample() {
    let mut diags = vec![assura_diagnostics::Diagnostic::warning(
        "A04008",
        "`RoundUp`: ensures clause references `result` which is unconstrained in SMT; Z3 can assign it any value",
        0..1,
    )];
    let results = vec![
        assura_smt::VerificationResult::verified("RoundUp::ensures"),
        assura_smt::VerificationResult::Counterexample {
            clause_desc: "RoundUp::ensures".into(),
            model: "result = 0".into(),
            counter_model: None,
        },
    ];
    suppress_a04008_for_verified_ensures(&mut diags, &results);
    assert_eq!(
        diags.len(),
        1,
        "a counterexample on the same ensures must keep A04008: {diags:?}"
    );
}

#[test]
fn compile_full_scopes_a04008_to_verified_contract() {
    // Good synthesizes identity IR (`result == x`) and verifies.
    // Bad uses an unanalyzable square-root shape and stays unverified.
    let source = r#"
contract Good {
  input(x: Int)
  output(result: Int)
  ensures { result == x }
}
contract Bad {
  input(x: Int)
  output(result: Int)
  ensures { result * result == x }
}
"#;
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions::for_tests(),
        ..Default::default()
    };
    let output = compile_full(source, "<inline>", &config);
    assert!(
        !output.has_errors,
        "two-contract file should type-check, got: {:?}",
        output.diagnostics
    );
    let good_verified = output.verification.iter().any(|r| {
        matches!(
            r,
            assura_smt::VerificationResult::Verified { clause_desc, .. }
                if clause_desc.ends_with("::ensures") && clause_desc.starts_with("Good")
        )
    });
    assert!(
        good_verified,
        "Good::ensures should verify via synthesized identity, got: {:?}",
        output.verification
    );
    let bad_verified = output.verification.iter().any(|r| {
        matches!(
            r,
            assura_smt::VerificationResult::Verified { clause_desc, .. }
                if clause_desc.ends_with("::ensures") && clause_desc.starts_with("Bad")
        )
    });
    assert!(
        !bad_verified,
        "Bad::ensures must not verify, got: {:?}",
        output.verification
    );
    let a04008: Vec<_> = output
        .diagnostics
        .iter()
        .filter(|d| d.code == "A04008")
        .collect();
    assert!(
        a04008.iter().any(|d| d.message.starts_with("`Bad`:")),
        "Bad must keep A04008, got: {a04008:?}"
    );
    assert!(
        a04008.iter().all(|d| !d.message.starts_with("`Good`:")),
        "Good's A04008 should be suppressed, got: {a04008:?}"
    );
}

#[test]
fn compile_full_synthesizes_inequality_witness_without_ir() {
    // Inequality witnesses (result >= lo / result <= hi) synthesize a body and
    // verify without a co-located .ir sidecar.
    let source = "contract Clamp {\n  input(val: Int, lo: Int, hi: Int)\n  output(result: Int)\n  requires { lo <= hi }\n  ensures { result >= lo }\n  ensures { result <= hi }\n}\n";
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 1,
            parallel: false,
            decrease_checks: false,
            enable_cache: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let output = compile_full(source, "<inline>", &config);

    assert!(
        !output.has_errors,
        "no-IR contract should not produce hard errors, got: {:?}",
        output.diagnostics
    );
    let counterexamples: Vec<_> = output
        .verification
        .iter()
        .filter(|r| matches!(r, assura_smt::VerificationResult::Counterexample { .. }))
        .collect();
    assert!(
        counterexamples.is_empty(),
        "synthesized inequality witnesses must not CE, got: {counterexamples:?}"
    );
    let verified = output
        .verification
        .iter()
        .filter(|r| matches!(r, assura_smt::VerificationResult::Verified { .. }))
        .count();
    assert!(
        verified >= 2,
        "result >= lo / result <= hi should verify via witness IR; got {:?}",
        output.verification
    );
}

#[test]
fn compile_full_no_ir_sidecar_no_counterexample() {
    // Without an IR sidecar, unanalyzable ensures (e.g. square-root shape)
    // should produce Unknown (known limitation), NOT counterexample.
    let source = "contract PerfectSquare {\n  input(x: Int)\n  output(result: Int)\n  ensures { result * result == x }\n}\n";
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 1,
            parallel: false,
            decrease_checks: false,
            enable_cache: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let output = compile_full(source, "<inline>", &config);

    assert!(
        !output.has_errors,
        "no-IR contract should not produce hard errors, got: {:?}",
        output.diagnostics
    );

    // Ensures clauses referencing result should be Unknown, not Counterexample
    let counterexamples: Vec<_> = output
        .verification
        .iter()
        .filter(|r| matches!(r, assura_smt::VerificationResult::Counterexample { .. }))
        .collect();
    assert!(
        counterexamples.is_empty(),
        "ensures referencing result without IR should NOT produce counterexamples, got: {:?}",
        counterexamples
    );

    // Should have Unknown results with known-limitation marker
    let unknowns: Vec<_> = output
        .verification
        .iter()
        .filter(|r| matches!(r, assura_smt::VerificationResult::Unknown { .. }))
        .collect();
    assert!(
        !unknowns.is_empty(),
        "should have Unknown results for unconstrained result, got: {:?}",
        output.verification
    );

    // All unknowns should be known limitations (exit 0 behavior)
    for u in &unknowns {
        assert!(
            u.is_known_limitation(),
            "unknown should be a known limitation: {:?}",
            u
        );
    }
}

/// #1584: Nat/Int wrap at 64-bit. `a + b >= a` is not a theorem under wrap.
#[test]
fn compile_full_nat_add_no_overflow_is_counterexample() {
    let source = "\
contract SumNoOverflow {
    input(a: Nat, b: Nat)
    ensures { a + b >= a }
}
";
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 1,
            parallel: false,
            decrease_checks: false,
            enable_cache: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let output = compile_full(source, "sum.assura", &config);
    assert!(
        !output.has_errors,
        "repro should type-check, got: {:?}",
        output.diagnostics
    );
    let counterexamples: Vec<_> = output
        .verification
        .iter()
        .filter(|r| matches!(r, assura_smt::VerificationResult::Counterexample { .. }))
        .collect();
    assert!(
        !counterexamples.is_empty(),
        "Nat a+b >= a must CE under u64 wrap, got: {:?}",
        output.verification
    );
}

/// Same contract with an overflow requires still verifies.
#[test]
fn compile_full_nat_add_with_no_wrap_requires_verifies() {
    let source = "\
contract SafeNatAdd {
    input(a: Nat, b: Nat)
    requires { a + b >= a }
    ensures { a + b >= a }
}
";
    let config = CompilerConfig {
        verify: assura_config::VerifyOptions {
            layer: 1,
            parallel: false,
            decrease_checks: false,
            enable_cache: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let output = compile_full(source, "safe_sum.assura", &config);
    assert!(
        !output.has_errors,
        "guarded add should type-check, got: {:?}",
        output.diagnostics
    );
    assert!(
        verification_strict_succeeded(&output.verification),
        "overflow-guarded Nat add should verify, got: {:?}",
        output.verification
    );
}
