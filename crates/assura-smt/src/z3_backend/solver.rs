//! Z3 solver interaction: validity/satisfiability checks, model extraction,
//! and clause description formatting.

use crate::*;
use z3::ast::Ast;
use z3::{Model, Params, SatResult, Solver, ast};

/// Z3 reports a budget stop as `timeout`, or as `canceled` when the
/// `solver2` stage is interrupted. Both are the clause timeout.
pub(crate) fn z3_unknown_is_timeout(reason: &str) -> bool {
    let reason = reason.to_ascii_lowercase();
    reason.contains("timeout") || reason.contains("canceled") || reason.contains("cancelled")
}

/// Apply a check timeout to both Z3 combined-solver stages.
///
/// `push`/`pop` switches Z3 to `solver2`. On Z3 5.1 the `timeout` parameter
/// does not apply to that stage. `solver2_timeout` is the matching limit.
pub(crate) fn set_solver_timeout(params: &mut Params, timeout_ms: u32) {
    #[cfg(test)]
    if RECORD_CLAUSE_TIMEOUT.load(std::sync::atomic::Ordering::SeqCst) {
        RECORDED_CLAUSE_TIMEOUTS
            .lock()
            .expect("recorded clause timeouts")
            .push(timeout_ms);
    }
    params.set_u32("timeout", timeout_ms);
    params.set_u32("solver2_timeout", timeout_ms);
}

#[cfg(test)]
static RECORD_CLAUSE_TIMEOUT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
static RECORDED_CLAUSE_TIMEOUTS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

/// Record `set_solver_timeout` values while `record` runs.
///
/// Parallel verify applies the timeout on a rayon worker, so a
/// thread-local on the test thread would stay empty.
#[cfg(test)]
pub(crate) fn record_clause_timeouts(record: impl FnOnce()) -> Vec<u32> {
    {
        let mut slot = RECORDED_CLAUSE_TIMEOUTS
            .lock()
            .expect("recorded clause timeouts");
        slot.clear();
    }
    RECORD_CLAUSE_TIMEOUT.store(true, std::sync::atomic::Ordering::SeqCst);
    record();
    RECORD_CLAUSE_TIMEOUT.store(false, std::sync::atomic::Ordering::SeqCst);
    RECORDED_CLAUSE_TIMEOUTS
        .lock()
        .expect("recorded clause timeouts")
        .clone()
}

// -----------------------------------------------------------------------
// Clause description helper
// -----------------------------------------------------------------------

/// Z3-backend facade; implementation in [`crate::verify_labels`].
pub(super) fn clause_desc(parent_name: &str, kind: &ClauseKind) -> String {
    crate::verify_labels::clause_desc(parent_name, kind)
}

// -----------------------------------------------------------------------
// Solver result interpretation
// -----------------------------------------------------------------------

// -----------------------------------------------------------------------
// Model extraction (T040)
// -----------------------------------------------------------------------

/// Parse a Z3 model into a structured `CounterexampleModel`.
///
/// Iterates over the constant declarations in the model, evaluates
/// each one with model completion, and collects `(name, value)` pairs.
/// Internal variables (prefixed with `__`) are excluded.
pub(super) fn extract_counter_model(model: &Model) -> CounterexampleModel {
    let mut variables: Vec<(String, String)> = Vec::new();
    for decl in model.iter() {
        // Skip non-constant declarations (uninterpreted functions with
        // arity > 0 produce multi-line `{ value }` blocks in the model)
        if decl.arity() > 0 {
            continue;
        }
        let name = decl.name();
        // Try to get the interpretation as a string
        let value = model
            .get_const_interp(&decl.apply(&[]))
            .map(|v| format!("{v}"))
            .unwrap_or_else(|| "?".into());
        // Boolean `req_N` literals are unsat-core trackers. An integer `req_0`
        // is a user input and stays.
        if crate::encode_atom_policy::is_requires_track_noise(&name, &value) {
            continue;
        }
        // Skip internal/fresh/coercion variables via shared policy, but keep contract
        // `result` binding (`__result` is classified internal by the same helper).
        if !crate::encode_atom_policy::is_counterexample_user_var(&name) {
            continue;
        }
        let clean_name = crate::encode_atom_policy::counterexample_display_name(&name).to_string();
        variables.push((clean_name, value));
    }
    // Sort for deterministic output
    variables.sort_by(|a, b| a.0.cmp(&b.0));
    CounterexampleModel { variables }
}

/// `set_params` returns `Result` since z3 0.24. A rejection means this Z3
/// does not accept the parameter, so the check must not run on defaults.
pub(crate) fn apply_solver_params(solver: &Solver, params: &Params) {
    if let Err(err) = solver.set_params(params) {
        panic!("Z3 rejected solver parameters: {err}");
    }
}

/// `pop` returns `Result` since z3 0.24. It fails when `n` is larger than
/// the number of `push` points, which is a bug in the caller.
pub(crate) fn pop_solver(solver: &Solver, n: u32) {
    if let Err(err) = solver.pop(n) {
        panic!("Z3 rejected solver pop: {err}");
    }
}

// -----------------------------------------------------------------------
// Unsat core helpers (#266)
// -----------------------------------------------------------------------

/// Enable unsat-core production and optional core minimization on a solver.
pub(crate) fn enable_unsat_cores(solver: &Solver) {
    let mut params = Params::new();
    params.set_bool("unsat_core", true);
    params.set_bool("smt.core.minimize", true);
    apply_solver_params(solver, &params);
}

/// Assert `expr` and track it under `label` for unsat-core extraction.
pub(crate) fn assert_tracked(solver: &Solver, expr: &ast::Bool, label: &str) {
    let track = ast::Bool::new_const(label);
    solver.assert_and_track(expr, &track);
}

/// Extract tracking-label names from the solver's unsat core after UNSAT.
pub(crate) fn extract_unsat_core_labels(solver: &Solver) -> Option<Vec<String>> {
    let core = solver.get_unsat_core();
    if core.is_empty() {
        return None;
    }
    let mut labels: Vec<String> = core.iter().map(|b| b.decl().name().to_string()).collect();
    labels.sort();
    labels.dedup();
    Some(labels)
}

// -----------------------------------------------------------------------
// Solver result interpretation
// -----------------------------------------------------------------------

/// Interpret solver result for a validity check (ensures/rule).
/// We negate the goal and check-sat: UNSAT = valid.
/// Run Z3 `check` and map to a shared [`crate::solver_outcome_policy::ClauseSatOutcome`].
pub(super) fn z3_clause_sat_outcome(
    solver: &Solver,
) -> crate::solver_outcome_policy::ClauseSatOutcome {
    use crate::solver_outcome_policy::ClauseSatOutcome;
    match solver.check() {
        SatResult::Unsat => {
            let core = extract_unsat_core_labels(solver).unwrap_or_default();
            ClauseSatOutcome::unsat_with_core(core)
        }
        SatResult::Sat => {
            let (model_str, counter_model) = if let Some(m) = solver.get_model() {
                let cm = extract_counter_model(&m);
                (format!("{m}"), Some(cm))
            } else {
                ("(no model)".into(), None)
            };
            ClauseSatOutcome::sat(model_str, counter_model)
        }
        SatResult::Unknown => {
            let reason = solver
                .get_reason_unknown()
                .unwrap_or_else(|| "unknown".into());
            if z3_unknown_is_timeout(&reason) {
                ClauseSatOutcome::timeout()
            } else {
                ClauseSatOutcome::unknown(reason)
            }
        }
    }
}

pub(crate) fn check_validity(solver: &Solver, desc: String, results: &mut Vec<VerificationResult>) {
    // Validity polarity (ensures / must_not / decreases): use Ensures kind semantics.
    let outcome = z3_clause_sat_outcome(solver);
    results.push(crate::solver_outcome_policy::interpret_clause_check_result(
        &desc,
        &assura_ast::ClauseKind::Ensures,
        outcome,
    ));
}

/// Interpret solver result for a satisfiability check (invariant).
/// We assert the formula directly: SAT = satisfiable = good.
pub(super) fn check_satisfiability(
    solver: &Solver,
    desc: String,
    results: &mut Vec<VerificationResult>,
) {
    let outcome = z3_clause_sat_outcome(solver);
    results.push(crate::solver_outcome_policy::interpret_clause_check_result(
        &desc,
        &assura_ast::ClauseKind::Invariant,
        outcome,
    ));
}

#[cfg(test)]
mod tests {
    use super::z3_unknown_is_timeout;

    #[test]
    fn canceled_unknown_is_a_timeout() {
        assert!(z3_unknown_is_timeout("timeout"));
        assert!(z3_unknown_is_timeout("canceled"));
        assert!(z3_unknown_is_timeout("cancelled"));
        assert!(!z3_unknown_is_timeout("incomplete (theory arithmetic)"));
    }

    /// Discarding `set_params` / `pop`'s `Result` would let this pass without a panic.
    #[cfg(feature = "z3-verify")]
    #[test]
    fn rejected_solver_params_and_pop_panic() {
        z3::with_z3_config(&z3::Config::new(), || {
            let solver = z3::Solver::new();
            let mut params = z3::Params::new();
            params.set_bool("assura_not_a_z3_param", true);
            let params_panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                super::apply_solver_params(&solver, &params);
            }));
            let params_msg = panic_payload(
                params_panic
                    .expect_err("apply_solver_params must panic when Z3 rejects a parameter"),
            );
            assert!(
                params_msg.contains("Z3 rejected solver parameters"),
                "unexpected panic: {params_msg}"
            );

            let pop_panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                super::pop_solver(&solver, 1);
            }));
            let pop_msg = panic_payload(
                pop_panic.expect_err("pop_solver must panic when pop has no matching push"),
            );
            assert!(
                pop_msg.contains("Z3 rejected solver pop"),
                "unexpected panic: {pop_msg}"
            );
        });
    }

    #[cfg(feature = "z3-verify")]
    fn panic_payload(err: Box<dyn std::any::Any + Send>) -> String {
        if let Some(msg) = err.downcast_ref::<String>() {
            msg.clone()
        } else if let Some(msg) = err.downcast_ref::<&str>() {
            (*msg).to_string()
        } else {
            "<non-string panic>".to_string()
        }
    }
}
