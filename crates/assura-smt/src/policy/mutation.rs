//! One-operator mutants of an implementation [`IrFunction`] body.
//!
//! Used to notice an `ensures` that still verifies after the body changes.
//! Heuristic IR and spec predicates are out of scope. See #1790 and #1791.

use crate::ir::{IrArithOp, IrCmpOp, IrExprKind, IrFunction, IrLiteral};
use crate::result::VerificationResult;

/// Most mutants re-verified for one function. Further sites are counted
/// and not queried.
pub(crate) const MUTATION_CAP: usize = 8;

/// One full clone of a function with a single body edit applied.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BodyMutant {
    pub description: String,
    pub function: IrFunction,
}

/// What the ensures rows said about one mutant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MutantOutcome {
    /// Some ensures row is a counterexample.
    Killed,
    /// Every ensures row verified.
    Survived,
    /// Timeout or unknown, and no counterexample.
    Inconclusive,
    /// The contract has no ensures rows.
    NoEnsures,
}

/// Eligible single-edit clones, in body order, capped at [`MUTATION_CAP`].
///
/// `dropped` is how many eligible edits were past the cap. `func` is not
/// modified.
pub(crate) fn enumerate_body_mutants(func: &IrFunction) -> (Vec<BodyMutant>, u32) {
    let mut sites = Vec::new();
    for (index, instr) in func.body.iter().enumerate() {
        sites.extend(edits_for(index, &instr.expr));
    }
    let dropped = sites.len().saturating_sub(MUTATION_CAP) as u32;
    let mutants = sites
        .into_iter()
        .take(MUTATION_CAP)
        .map(|(index, expr, description)| {
            let mut function = func.clone();
            function.body[index].expr = expr;
            BodyMutant {
                description,
                function,
            }
        })
        .collect();
    (mutants, dropped)
}

/// Classify `::ensures` rows for `contract`. Other clauses are ignored.
pub(crate) fn classify_contract_ensures(
    contract: &str,
    results: &[VerificationResult],
) -> MutantOutcome {
    let rows: Vec<&VerificationResult> = results
        .iter()
        .filter(|r| r.contract_name() == contract && r.clause_desc().ends_with("::ensures"))
        .collect();
    if rows.is_empty() {
        return MutantOutcome::NoEnsures;
    }
    if rows
        .iter()
        .any(|r| matches!(r, VerificationResult::Counterexample { .. }))
    {
        return MutantOutcome::Killed;
    }
    if rows.iter().any(|r| {
        matches!(
            r,
            VerificationResult::Timeout { .. } | VerificationResult::Unknown { .. }
        )
    }) {
        return MutantOutcome::Inconclusive;
    }
    if rows
        .iter()
        .all(|r| matches!(r, VerificationResult::Verified { .. }))
    {
        return MutantOutcome::Survived;
    }
    MutantOutcome::Inconclusive
}

fn edits_for(index: usize, expr: &IrExprKind) -> Vec<(usize, IrExprKind, String)> {
    match expr {
        IrExprKind::Arith { op, lhs, rhs } => {
            let next = swap_arith(*op);
            vec![(
                index,
                IrExprKind::Arith {
                    op: next,
                    lhs: *lhs,
                    rhs: *rhs,
                },
                arith_desc(*op).to_string(),
            )]
        }
        IrExprKind::Cmp { op, lhs, rhs } => {
            let next = swap_cmp(*op);
            vec![(
                index,
                IrExprKind::Cmp {
                    op: next,
                    lhs: *lhs,
                    rhs: *rhs,
                },
                cmp_desc(*op).to_string(),
            )]
        }
        IrExprKind::Const(IrLiteral::Int(v)) => int_replacements(*v)
            .into_iter()
            .map(|(n, description)| (index, IrExprKind::Const(IrLiteral::Int(n)), description))
            .collect(),
        IrExprKind::Const(IrLiteral::Bool(b)) => {
            let description = if *b {
                "lit true -> false"
            } else {
                "lit false -> true"
            };
            vec![(
                index,
                IrExprKind::Const(IrLiteral::Bool(!b)),
                description.to_string(),
            )]
        }
        _ => Vec::new(),
    }
}

fn swap_arith(op: IrArithOp) -> IrArithOp {
    match op {
        IrArithOp::Add => IrArithOp::Sub,
        IrArithOp::Sub => IrArithOp::Add,
        IrArithOp::Mul => IrArithOp::Div,
        IrArithOp::Div => IrArithOp::Mul,
        IrArithOp::Mod => IrArithOp::Div,
    }
}

fn arith_desc(op: IrArithOp) -> &'static str {
    match op {
        IrArithOp::Add => "+ -> -",
        IrArithOp::Sub => "- -> +",
        IrArithOp::Mul => "* -> /",
        IrArithOp::Div => "/ -> *",
        IrArithOp::Mod => "% -> /",
    }
}

fn swap_cmp(op: IrCmpOp) -> IrCmpOp {
    match op {
        IrCmpOp::Lt => IrCmpOp::Le,
        IrCmpOp::Le => IrCmpOp::Lt,
        IrCmpOp::Gt => IrCmpOp::Ge,
        IrCmpOp::Ge => IrCmpOp::Gt,
        IrCmpOp::Eq => IrCmpOp::Ne,
        IrCmpOp::Ne => IrCmpOp::Eq,
    }
}

fn cmp_desc(op: IrCmpOp) -> &'static str {
    match op {
        IrCmpOp::Lt => "< -> <=",
        IrCmpOp::Le => "<= -> <",
        IrCmpOp::Gt => "> -> >=",
        IrCmpOp::Ge => ">= -> >",
        IrCmpOp::Eq => "== -> !=",
        IrCmpOp::Ne => "!= -> ==",
    }
}

fn int_replacements(v: i64) -> Vec<(i64, String)> {
    let mut out = Vec::new();
    if v == 0 {
        out.push((1, "lit 0 -> 1".to_string()));
        return out;
    }
    out.push((0, format!("lit {v} -> 0")));
    if let Some(plus) = v.checked_add(1) {
        out.push((plus, format!("lit {v} -> {plus}")));
    }
    if v >= 2 {
        let minus = v - 1;
        out.push((minus, format!("lit {v} -> {minus}")));
    }
    out
}

/// Re-verify non-heuristic IR bodies and stamp survivors onto `results`.
///
/// The caller must already have run the original verify. This function
/// returns `results` unchanged when mutation is disabled.
pub(crate) fn apply_warnings(
    typed: &crate::TypedFile,
    options: &assura_config::VerifyOptions,
    loaded: &crate::LoadedVerifyExtras,
    mut results: Vec<VerificationResult>,
) -> Vec<VerificationResult> {
    if !options.spec_mutation {
        return results;
    }
    let names: Vec<String> = loaded
        .ir_map
        .keys()
        .filter(|name| !loaded.heuristic_names.iter().any(|h| h == *name))
        .cloned()
        .collect();
    for name in names {
        if !original_ensures_all_verified(&name, &results) {
            continue;
        }
        let Some(func) = loaded.ir_map.get(&name) else {
            continue;
        };
        let (mutants, dropped) = enumerate_body_mutants(func);
        if mutants.is_empty() && dropped == 0 {
            continue;
        }
        let mut survivors = Vec::new();
        for mutant in mutants {
            let outcome = verify_mutant(typed, options, loaded, &name, mutant.function);
            if outcome == MutantOutcome::Survived {
                survivors.push(mutant.description);
            }
        }
        stamp_ensures(&mut results, &name, &survivors, dropped);
    }
    results
}

fn original_ensures_all_verified(contract: &str, results: &[VerificationResult]) -> bool {
    let mut saw = false;
    for r in results {
        if r.contract_name() != contract || !r.clause_desc().ends_with("::ensures") {
            continue;
        }
        saw = true;
        if !matches!(r, VerificationResult::Verified { .. }) {
            return false;
        }
    }
    saw
}

fn verify_mutant(
    typed: &crate::TypedFile,
    options: &assura_config::VerifyOptions,
    loaded: &crate::LoadedVerifyExtras,
    name: &str,
    function: IrFunction,
) -> MutantOutcome {
    let mut ir_map = loaded.ir_map.clone();
    ir_map.insert(name.to_string(), function);
    let extras = crate::LoadedVerifyExtras {
        ir_map,
        block_map: loaded.block_map.clone(),
        heuristic_names: loaded.heuristic_names.clone(),
    };
    let mut opts = options.clone();
    opts.spec_mutation = false;
    opts.parallel = false;
    opts.enable_cache = false;
    opts.decrease_checks = false;
    let mutant_results = crate::Verifier::new(typed)
        .with_extras(&extras)
        .skip_mutation()
        .apply_options(opts)
        .verify();
    classify_contract_ensures(name, &mutant_results)
}

fn stamp_ensures(
    results: &mut [VerificationResult],
    contract: &str,
    survivors: &[String],
    dropped: u32,
) {
    if survivors.is_empty() && dropped == 0 {
        return;
    }
    for r in results.iter_mut() {
        let name = r.contract_name().to_string();
        let is_ensures = r.clause_desc().ends_with("::ensures");
        if let VerificationResult::Verified {
            weak_spec,
            mutation_dropped,
            ..
        } = r
            && name == contract
            && is_ensures
        {
            weak_spec.extend(survivors.iter().cloned());
            *mutation_dropped = dropped;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{IrExprKind, IrFunction, IrInstr, IrLiteral, IrSlotDecl};

    fn instr(target: usize, expr: IrExprKind) -> IrInstr {
        IrInstr {
            target,
            expr,
            ty: "Int".into(),
        }
    }

    fn empty_fn(body: Vec<IrInstr>) -> IrFunction {
        IrFunction {
            id: "#0".into(),
            params: vec![IrSlotDecl {
                slot: 0,
                ty: "Int".into(),
            }],
            return_type: "Int".into(),
            effects: "pure".into(),
            pre: None,
            post: None,
            body,
        }
    }

    fn add_body() -> IrFunction {
        empty_fn(vec![instr(
            2,
            IrExprKind::Arith {
                op: IrArithOp::Add,
                lhs: 0,
                rhs: 1,
            },
        )])
    }

    #[test]
    fn add_becomes_sub_and_original_is_unchanged() {
        let func = add_body();
        let (mutants, dropped) = enumerate_body_mutants(&func);
        assert_eq!(dropped, 0);
        assert_eq!(mutants.len(), 1);
        assert_eq!(mutants[0].description, "+ -> -");
        assert!(matches!(
            mutants[0].function.body[0].expr,
            IrExprKind::Arith {
                op: IrArithOp::Sub,
                ..
            }
        ));
        assert!(matches!(
            func.body[0].expr,
            IrExprKind::Arith {
                op: IrArithOp::Add,
                ..
            }
        ));
    }

    #[test]
    fn cap_drops_sites_past_eight() {
        let body = (0..11)
            .map(|i| {
                instr(
                    i,
                    IrExprKind::Arith {
                        op: IrArithOp::Add,
                        lhs: 0,
                        rhs: 1,
                    },
                )
            })
            .collect();
        let (mutants, dropped) = enumerate_body_mutants(&empty_fn(body));
        assert_eq!(mutants.len(), 8);
        assert_eq!(dropped, 3);
    }

    #[test]
    fn load_is_not_a_mutant() {
        let func = empty_fn(vec![instr(1, IrExprKind::Load(0))]);
        let (mutants, dropped) = enumerate_body_mutants(&func);
        assert!(mutants.is_empty());
        assert_eq!(dropped, 0);
    }

    #[test]
    fn int_zero_and_bool_flip() {
        let func = empty_fn(vec![
            instr(1, IrExprKind::Const(IrLiteral::Int(0))),
            instr(2, IrExprKind::Const(IrLiteral::Bool(true))),
        ]);
        let (mutants, _) = enumerate_body_mutants(&func);
        let descriptions: Vec<&str> = mutants.iter().map(|m| m.description.as_str()).collect();
        assert_eq!(descriptions, ["lit 0 -> 1", "lit true -> false"]);
    }

    #[test]
    fn classify_survived_killed_and_timeout() {
        let verified = VerificationResult::verified("Double::ensures");
        assert_eq!(
            classify_contract_ensures("Double", &[verified]),
            MutantOutcome::Survived
        );
        let killed = VerificationResult::Counterexample {
            clause_desc: "Double::ensures".into(),
            model: String::new(),
            counter_model: None,
        };
        assert_eq!(
            classify_contract_ensures("Double", &[killed]),
            MutantOutcome::Killed
        );
        let timeout = VerificationResult::Timeout {
            clause_desc: "Double::ensures".into(),
        };
        assert_eq!(
            classify_contract_ensures("Double", &[timeout]),
            MutantOutcome::Inconclusive
        );
        assert_eq!(
            classify_contract_ensures("Double", &[]),
            MutantOutcome::NoEnsures
        );
    }

    #[cfg(feature = "z3-verify")]
    mod solver {
        use super::*;

        const DOUBLE_IR: &str = r#"
module double {
  fn #0 : ($0: Int) -> Int ! pure
  {
    $1 = load $0 : Int
    $2 = arith add $0 $1 : Int
    $result = load $2 : Int
  }
}
"#;

        fn verify(source: &str, heuristic: bool, skip: bool) -> Vec<VerificationResult> {
            let typed = crate::test_util::typecheck_ok(source);
            let mut loaded =
                crate::LoadedVerifyExtras::from_ir_text(DOUBLE_IR, "Double").expect("ir parses");
            if heuristic {
                loaded.heuristic_names.push("Double".into());
            }
            let opts = assura_config::VerifyOptions {
                spec_mutation: true,
                ..assura_config::VerifyOptions::for_tests()
            };
            let mut verifier = crate::Verifier::new(&typed)
                .with_extras(&loaded)
                .apply_options(opts);
            if skip {
                verifier = verifier.skip_mutation();
            }
            verifier.verify()
        }

        fn ensures_weak_spec(results: &[VerificationResult]) -> Vec<String> {
            results
                .iter()
                .find_map(|r| match r {
                    VerificationResult::Verified {
                        clause_desc,
                        weak_spec,
                        ..
                    } if clause_desc.ends_with("::ensures") => Some(weak_spec.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        }

        #[test]
        fn tight_sum_kills_plus_to_minus() {
            let results = verify(
                "contract Double {\n  input(x: Int)\n  output(result: Int)\n  requires { x >= 0 }\n  ensures { result == x + x }\n}\n",
                false,
                false,
            );
            let weak = ensures_weak_spec(&results);
            assert!(
                weak.is_empty(),
                "tight ensures must kill + -> -, got {results:?}"
            );
            assert!(
                results.iter().any(|r| {
                    matches!(r, VerificationResult::Verified { clause_desc, .. } if clause_desc.ends_with("::ensures"))
                }),
                "original ensures should verify, got {results:?}"
            );
        }

        #[test]
        fn loose_nonneg_survives_plus_to_minus() {
            let results = verify(
                "contract Double {\n  input(x: Int)\n  output(result: Int)\n  requires { x >= 0 }\n  ensures { result >= 0 }\n}\n",
                false,
                false,
            );
            let weak = ensures_weak_spec(&results);
            assert!(
                weak.iter().any(|d| d == "+ -> -"),
                "loose ensures should survive + -> -, got {results:?}"
            );
            let json = results
                .iter()
                .find(|r| r.clause_desc().ends_with("::ensures"))
                .expect("ensures row")
                .to_json_value();
            assert_eq!(json["status"], "verified");
            assert!(
                json["weak_spec"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v == "+ -> -"))
            );
        }

        #[test]
        fn heuristic_ir_is_not_mutated() {
            let results = verify(
                "contract Double {\n  input(x: Int)\n  output(result: Int)\n  requires { x >= 0 }\n  ensures { result >= 0 }\n}\n",
                true,
                false,
            );
            assert!(
                ensures_weak_spec(&results).is_empty(),
                "heuristic bodies are not mutants, got {results:?}"
            );
        }

        #[test]
        fn skip_mutation_does_not_stamp() {
            let results = verify(
                "contract Double {\n  input(x: Int)\n  output(result: Int)\n  requires { x >= 0 }\n  ensures { result >= 0 }\n}\n",
                false,
                true,
            );
            assert!(
                ensures_weak_spec(&results).is_empty(),
                "skip_mutation must not stamp, got {results:?}"
            );
        }
    }
}
