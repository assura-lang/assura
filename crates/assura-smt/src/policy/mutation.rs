//! One-operator mutants of an implementation [`IrFunction`] body.
//!
//! Used to notice an `ensures` that still verifies after the body changes.
//! Heuristic IR and spec predicates are out of scope. See #1790, #1791,
//! #1793, and #1794.

use std::collections::HashMap;

use crate::encode_method_policy::{KnownBuiltin, classify_known_builtin, pattern_hash_name};
use crate::havoc_assume::RESULT_SLOT;
use crate::ir::{IrArithOp, IrCmpOp, IrExprKind, IrFunction, IrLiteral, IrMatchPattern};
use crate::ir_encode::slot_type_map;
use crate::ir_type_ctx::{IrTypeContext, base_type_name};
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
#[cfg(test)]
pub(crate) fn enumerate_body_mutants(
    func: &IrFunction,
    type_ctx: &IrTypeContext<'_>,
    blocks: &HashMap<usize, Vec<crate::ir::IrInstr>>,
) -> (Vec<BodyMutant>, u32) {
    let callees = HashMap::new();
    enumerate_with_call_policy(
        func,
        type_ctx,
        blocks,
        &CallSwapPolicy {
            orders: vec![BuiltinCallOrder::Z3],
            callees: &callees,
        },
    )
}

fn enumerate_with_call_policy(
    func: &IrFunction,
    type_ctx: &IrTypeContext<'_>,
    blocks: &HashMap<usize, Vec<crate::ir::IrInstr>>,
    calls: &CallSwapPolicy<'_>,
) -> (Vec<BodyMutant>, u32) {
    let mut slot_tys = slot_type_map(func);
    let mut sites = Vec::new();
    for (index, instr) in func.body.iter().enumerate() {
        sites.extend(edits_for(
            index,
            &instr.expr,
            &slot_tys,
            type_ctx,
            blocks,
            calls,
        ));
        if instr.target != RESULT_SLOT {
            slot_tys.insert(instr.target, instr.ty.clone());
        }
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

fn edits_for(
    instr_index: usize,
    expr: &IrExprKind,
    slot_tys: &HashMap<usize, String>,
    type_ctx: &IrTypeContext<'_>,
    blocks: &HashMap<usize, Vec<crate::ir::IrInstr>>,
    calls: &CallSwapPolicy<'_>,
) -> Vec<(usize, IrExprKind, String)> {
    match expr {
        IrExprKind::Arith { op, lhs, rhs } => {
            let next = swap_arith(*op);
            vec![(
                instr_index,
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
                instr_index,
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
            .map(|(n, description)| {
                (
                    instr_index,
                    IrExprKind::Const(IrLiteral::Int(n)),
                    description,
                )
            })
            .collect(),
        IrExprKind::Const(IrLiteral::Bool(b)) => {
            let description = if *b {
                "lit true -> false"
            } else {
                "lit false -> true"
            };
            vec![(
                instr_index,
                IrExprKind::Const(IrLiteral::Bool(!b)),
                description.to_string(),
            )]
        }
        IrExprKind::Field { slot, index, name } => match name {
            Some(name) => named_field_edits(instr_index, *slot, name, slot_tys, type_ctx),
            None => numeric_field_edits(instr_index, *slot, *index),
        },
        IrExprKind::Call { func, args } => call_arg_edit(instr_index, func, args, calls),
        IrExprKind::If {
            cond,
            then_block,
            else_block,
        } => branch_edit(instr_index, *cond, *then_block, *else_block, blocks),
        IrExprKind::Match { scrutinee, arms } => {
            match_arm_edit(instr_index, *scrutinee, arms, blocks)
        }
        _ => Vec::new(),
    }
}

fn branch_edit(
    instr_index: usize,
    cond: usize,
    then_block: usize,
    else_block: usize,
    blocks: &HashMap<usize, Vec<crate::ir::IrInstr>>,
) -> Vec<(usize, IrExprKind, String)> {
    if then_block == else_block
        || !blocks.contains_key(&then_block)
        || !blocks.contains_key(&else_block)
    {
        return Vec::new();
    }
    vec![(
        instr_index,
        IrExprKind::If {
            cond,
            then_block: else_block,
            else_block: then_block,
        },
        format!(
            "if ${cond} then #{then_block} else #{else_block} -> if ${cond} then #{else_block} else #{then_block}"
        ),
    )]
}

/// Swapping these arms changes the shared match fold in `encode_ir_expr`.
/// A wildcard replaces `result`. Equal patterns are first-match. Equal
/// integer tags overlap (`false`/`true` are 0/1, a string is
/// `pattern_hash_name`). Distinct strings are not hashed, so an FNV
/// collision is a missed site.
fn first_arms_swap_changes_term(a: &IrMatchPattern, b: &IrMatchPattern) -> bool {
    if matches!(a, IrMatchPattern::Wildcard) || matches!(b, IrMatchPattern::Wildcard) || a == b {
        return true;
    }
    if matches!((a, b), (IrMatchPattern::Str(_), IrMatchPattern::Str(_))) {
        return false;
    }
    match (match_pattern_tag(a), match_pattern_tag(b)) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

fn match_pattern_tag(pat: &IrMatchPattern) -> Option<i64> {
    match pat {
        IrMatchPattern::Int(n) => Some(*n),
        IrMatchPattern::Bool(true) => Some(1),
        IrMatchPattern::Bool(false) => Some(0),
        IrMatchPattern::Str(s) => Some(pattern_hash_name(s)),
        IrMatchPattern::Wildcard => None,
    }
}

fn render_match_pattern(pat: &IrMatchPattern) -> String {
    match pat {
        IrMatchPattern::Int(n) => n.to_string(),
        IrMatchPattern::Bool(true) => "true".to_string(),
        IrMatchPattern::Bool(false) => "false".to_string(),
        IrMatchPattern::Str(s) => format!("\"{s}\""),
        IrMatchPattern::Wildcard => "_".to_string(),
    }
}

fn match_arm_edit(
    instr_index: usize,
    scrutinee: usize,
    arms: &[(IrMatchPattern, usize)],
    blocks: &HashMap<usize, Vec<crate::ir::IrInstr>>,
) -> Vec<(usize, IrExprKind, String)> {
    if arms.len() < 2 {
        return Vec::new();
    }
    let (pat0, block0) = &arms[0];
    let (pat1, block1) = &arms[1];
    if block0 == block1 || !blocks.contains_key(block0) || !blocks.contains_key(block1) {
        return Vec::new();
    }
    if !first_arms_swap_changes_term(pat0, pat1) {
        return Vec::new();
    }
    let mut swapped = arms.to_vec();
    swapped.swap(0, 1);
    let description = format!(
        "match ${scrutinee} {{ {} => #{block0}, {} => #{block1} }} -> match ${scrutinee} {{ {} => #{block1}, {} => #{block0} }}",
        render_match_pattern(pat0),
        render_match_pattern(pat1),
        render_match_pattern(pat1),
        render_match_pattern(pat0),
    );
    vec![(
        instr_index,
        IrExprKind::Match {
            scrutinee,
            arms: swapped,
        },
        description,
    )]
}

fn named_field_edits(
    instr_index: usize,
    slot: usize,
    name: &str,
    slot_tys: &HashMap<usize, String>,
    type_ctx: &IrTypeContext<'_>,
) -> Vec<(usize, IrExprKind, String)> {
    let Some(slot_ty) = slot_tys.get(&slot) else {
        return Vec::new();
    };
    let Some(fields) = type_ctx.field_names_for(base_type_name(slot_ty)) else {
        return Vec::new();
    };
    let Some(pos) = fields.iter().position(|field| *field == name) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if pos + 1 < fields.len() {
        push_named_neighbor(&mut out, instr_index, slot, name, pos + 1, fields[pos + 1]);
    }
    if pos > 0 {
        push_named_neighbor(&mut out, instr_index, slot, name, pos - 1, fields[pos - 1]);
    }
    out
}

fn push_named_neighbor(
    out: &mut Vec<(usize, IrExprKind, String)>,
    instr_index: usize,
    slot: usize,
    name: &str,
    neighbor_index: usize,
    neighbor: &str,
) {
    if neighbor == name {
        return;
    }
    out.push((
        instr_index,
        IrExprKind::Field {
            slot,
            index: neighbor_index,
            name: Some(neighbor.to_string()),
        },
        format!("field ${slot} .{name} -> .{neighbor}"),
    ));
}

fn numeric_field_edits(
    instr_index: usize,
    slot: usize,
    index: usize,
) -> Vec<(usize, IrExprKind, String)> {
    let mut out = Vec::new();
    if let Some(next) = index.checked_add(1) {
        out.push((
            instr_index,
            IrExprKind::Field {
                slot,
                index: next,
                name: None,
            },
            format!("field ${slot} .{index} -> .{next}"),
        ));
    }
    if index > 0 {
        let prev = index - 1;
        out.push((
            instr_index,
            IrExprKind::Field {
                slot,
                index: prev,
                name: None,
            },
            format!("field ${slot} .{index} -> .{prev}"),
        ));
    }
    out
}

/// How a two-argument builtin call is encoded for one solver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BuiltinCallOrder {
    /// Z3. `concat` is integer addition. `append` stays a UF.
    Z3,
    /// Native CVC5. `concat` and `append` are length sums.
    NativeCvc5,
    /// CVC5 shell. Both print `(__concat a b)` with no commutativity axiom.
    Shell,
}

struct CallSwapPolicy<'a> {
    /// Solvers that can still return `Verified` for this check.
    /// A swap is skipped when any of them treats it as commutative,
    /// because that `Verified` wins the portfolio merge.
    orders: Vec<BuiltinCallOrder>,
    callees: &'a HashMap<String, IrFunction>,
}

/// Orders for the solvers `verify_with_options_impl` actually runs.
/// `z3_verify` and `cvc5_native` are arguments so tests can cover the
/// feature combinations this build does not enable.
fn builtin_call_orders(
    solver: assura_config::SolverChoice,
    z3_verify: bool,
    cvc5_native: bool,
) -> Vec<BuiltinCallOrder> {
    match solver {
        assura_config::SolverChoice::Cvc5 if cvc5_native => vec![BuiltinCallOrder::NativeCvc5],
        assura_config::SolverChoice::Cvc5 => vec![BuiltinCallOrder::Shell],
        assura_config::SolverChoice::Z3 => vec![BuiltinCallOrder::Z3],
        assura_config::SolverChoice::Portfolio => {
            let mut orders = Vec::new();
            if z3_verify {
                orders.push(BuiltinCallOrder::Z3);
            }
            orders.push(if cvc5_native {
                BuiltinCallOrder::NativeCvc5
            } else {
                BuiltinCallOrder::Shell
            });
            orders
        }
    }
}

fn call_policy_for<'a>(
    options: &assura_config::VerifyOptions,
    ir_map: &'a HashMap<String, IrFunction>,
) -> CallSwapPolicy<'a> {
    CallSwapPolicy {
        orders: builtin_call_orders(
            options.solver,
            cfg!(feature = "z3-verify"),
            cfg!(feature = "cvc5-verify"),
        ),
        callees: ir_map,
    }
}

/// `min`, `max`, and arity-3 `clamp` are commutative on every solver.
/// Builtin `concat` is integer addition on Z3 and a length sum on native
/// CVC5. A callee body stored under the call name is inlined first, so
/// that swap still changes the term.
fn call_swap_is_noop(func: &str, arity: usize, policy: &CallSwapPolicy<'_>) -> bool {
    if policy
        .callees
        .get(func)
        .is_some_and(|body| body.params.len() == arity)
    {
        return false;
    }
    match classify_known_builtin(func, arity) {
        Some(KnownBuiltin::Min | KnownBuiltin::Max | KnownBuiltin::Clamp) => true,
        Some(KnownBuiltin::Concat) => policy
            .orders
            .iter()
            .any(|order| matches!(order, BuiltinCallOrder::Z3 | BuiltinCallOrder::NativeCvc5)),
        Some(KnownBuiltin::Append) => policy.orders.contains(&BuiltinCallOrder::NativeCvc5),
        _ => false,
    }
}

fn call_arg_edit(
    instr_index: usize,
    func: &str,
    args: &[usize],
    policy: &CallSwapPolicy<'_>,
) -> Vec<(usize, IrExprKind, String)> {
    if args.len() < 2 || args[0] == args[1] || call_swap_is_noop(func, args.len(), policy) {
        return Vec::new();
    }
    let mut swapped = args.to_vec();
    swapped.swap(0, 1);
    let before = format_slots(args);
    let after = format_slots(&swapped);
    vec![(
        instr_index,
        IrExprKind::Call {
            func: func.to_string(),
            args: swapped,
        },
        format!("call {func} {before} -> {after}"),
    )]
}

fn format_slots(args: &[usize]) -> String {
    let inner = args
        .iter()
        .map(|slot| format!("${slot}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("({inner})")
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
    // -1 + 1 is 0, already queued. A second copy spends a cap slot.
    if let Some(plus) = v.checked_add(1)
        && plus != 0
    {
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
/// The caller must already have run the original verify. There is no
/// config field for this pass: `assura-smt` packages against the published
/// `assura-config`, which cannot grow a field in the same crate release.
/// Callers that must not nest set `Verifier::skip_mutation`.
pub(crate) fn apply_warnings(
    typed: &crate::TypedFile,
    options: &assura_config::VerifyOptions,
    loaded: &crate::LoadedVerifyExtras,
    mut results: Vec<VerificationResult>,
) -> Vec<VerificationResult> {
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
        let type_ctx = crate::ir_type_ctx::IrTypeContext::from_type_env(Some(&typed.type_env));
        let empty_blocks = HashMap::new();
        let blocks = loaded.block_map.get(&name).unwrap_or(&empty_blocks);
        let (mutants, dropped) = enumerate_with_call_policy(
            func,
            &type_ctx,
            blocks,
            &call_policy_for(options, &loaded.ir_map),
        );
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
    use crate::ir::{IrExprKind, IrFunction, IrInstr, IrLiteral, IrMatchPattern, IrSlotDecl};
    use std::collections::HashMap;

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
        let (mutants, dropped) = enumerate_body_mutants(
            &func,
            &crate::ir_type_ctx::IrTypeContext::default(),
            &HashMap::new(),
        );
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
    fn cmp_eq_becomes_ne() {
        let func = empty_fn(vec![instr(
            1,
            IrExprKind::Cmp {
                op: IrCmpOp::Eq,
                lhs: 0,
                rhs: 1,
            },
        )]);
        let (mutants, _) = enumerate_body_mutants(
            &func,
            &crate::ir_type_ctx::IrTypeContext::default(),
            &HashMap::new(),
        );
        assert_eq!(mutants.len(), 1);
        assert_eq!(mutants[0].description, "== -> !=");
        assert!(matches!(
            mutants[0].function.body[0].expr,
            IrExprKind::Cmp {
                op: IrCmpOp::Ne,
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
        let (mutants, dropped) = enumerate_body_mutants(
            &empty_fn(body),
            &crate::ir_type_ctx::IrTypeContext::default(),
            &HashMap::new(),
        );
        assert_eq!(mutants.len(), 8);
        assert_eq!(dropped, 3);
    }

    #[test]
    fn load_is_not_a_mutant() {
        let func = empty_fn(vec![instr(1, IrExprKind::Load(0))]);
        let (mutants, dropped) = enumerate_body_mutants(
            &func,
            &crate::ir_type_ctx::IrTypeContext::default(),
            &HashMap::new(),
        );
        assert!(mutants.is_empty());
        assert_eq!(dropped, 0);
    }

    #[test]
    fn int_zero_and_bool_flip() {
        let func = empty_fn(vec![
            instr(1, IrExprKind::Const(IrLiteral::Int(0))),
            instr(2, IrExprKind::Const(IrLiteral::Bool(true))),
        ]);
        let (mutants, _) = enumerate_body_mutants(
            &func,
            &crate::ir_type_ctx::IrTypeContext::default(),
            &HashMap::new(),
        );
        let descriptions: Vec<&str> = mutants.iter().map(|m| m.description.as_str()).collect();
        assert_eq!(descriptions, ["lit 0 -> 1", "lit true -> false"]);
    }

    #[test]
    fn int_two_literal_replacements() {
        let func = empty_fn(vec![instr(1, IrExprKind::Const(IrLiteral::Int(2)))]);
        let (descriptions, _) = with_ctx(&func, None);
        assert_eq!(descriptions, ["lit 2 -> 0", "lit 2 -> 3", "lit 2 -> 1"]);
    }

    #[test]
    fn int_minus_one_is_one_replacement() {
        let (mutants, _) = enumerate_one(IrExprKind::Const(IrLiteral::Int(-1)), &HashMap::new());
        assert_eq!(mutants.len(), 1);
        assert_eq!(mutants[0].description, "lit -1 -> 0");
        let (descriptions, _) = with_ctx(
            &empty_fn(vec![instr(1, IrExprKind::Const(IrLiteral::Int(-2)))]),
            None,
        );
        assert_eq!(descriptions, ["lit -2 -> 0", "lit -2 -> -1"]);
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

    fn point_env() -> assura_types::TypeEnv {
        let mut env = assura_types::TypeEnv::new();
        env.struct_fields.insert(
            "Point".into(),
            vec![
                ("x".into(), assura_types::Type::Int),
                ("y".into(), assura_types::Type::Int),
            ],
        );
        env
    }

    fn with_ctx(func: &IrFunction, env: Option<&assura_types::TypeEnv>) -> (Vec<String>, u32) {
        let ctx = crate::ir_type_ctx::IrTypeContext::from_type_env(env);
        let (mutants, dropped) = enumerate_body_mutants(func, &ctx, &HashMap::new());
        (
            mutants.into_iter().map(|m| m.description).collect(),
            dropped,
        )
    }

    fn point_body(expr: IrExprKind) -> IrFunction {
        let mut func = empty_fn(vec![instr(1, expr)]);
        func.params[0].ty = "Point".into();
        func
    }

    #[test]
    fn numeric_field_index_zero_swaps_forward_only() {
        let func = point_body(IrExprKind::Field {
            slot: 0,
            index: 0,
            name: None,
        });
        let original = func.clone();
        let (descriptions, dropped) = with_ctx(&func, None);
        assert_eq!(dropped, 0);
        assert_eq!(descriptions, ["field $0 .0 -> .1"]);
        assert_eq!(func, original);
    }

    #[test]
    fn numeric_field_index_two_swaps_both_directions() {
        let func = point_body(IrExprKind::Field {
            slot: 0,
            index: 2,
            name: None,
        });
        let (descriptions, _) = with_ctx(&func, None);
        assert_eq!(descriptions, ["field $0 .2 -> .3", "field $0 .2 -> .1"]);
    }

    #[test]
    fn numeric_field_usize_max_has_no_forward_mutant() {
        let func = point_body(IrExprKind::Field {
            slot: 0,
            index: usize::MAX,
            name: None,
        });
        let (descriptions, _) = with_ctx(&func, None);
        assert_eq!(
            descriptions,
            [format!("field $0 .{} -> .{}", usize::MAX, usize::MAX - 1)]
        );
    }

    #[test]
    fn named_point_fields_swap_to_the_sibling() {
        let env = point_env();
        let x = point_body(IrExprKind::Field {
            slot: 0,
            index: 0,
            name: Some("x".into()),
        });
        let y = point_body(IrExprKind::Field {
            slot: 0,
            index: 0,
            name: Some("y".into()),
        });
        assert_eq!(
            with_ctx(&x, Some(&env)).0,
            ["field $0 .x -> .y".to_string()]
        );
        assert_eq!(
            with_ctx(&y, Some(&env)).0,
            ["field $0 .y -> .x".to_string()]
        );
    }

    #[test]
    fn named_field_without_layout_is_not_a_mutant() {
        let func = point_body(IrExprKind::Field {
            slot: 0,
            index: 0,
            name: Some("x".into()),
        });
        let (descriptions, dropped) = with_ctx(&func, None);
        assert!(descriptions.is_empty());
        assert_eq!(dropped, 0);

        let mut solo = assura_types::TypeEnv::new();
        solo.struct_fields.insert(
            "Solo".into(),
            vec![("only".into(), assura_types::Type::Int)],
        );
        let mut func = point_body(IrExprKind::Field {
            slot: 0,
            index: 0,
            name: Some("only".into()),
        });
        func.params[0].ty = "Solo".into();
        let (descriptions, dropped) = with_ctx(&func, Some(&solo));
        assert!(descriptions.is_empty(), "{descriptions:?}");
        assert_eq!(dropped, 0);
    }

    #[test]
    fn call_swaps_only_two_distinct_leading_slots() {
        let none = [
            IrExprKind::Call {
                func: "f".into(),
                args: vec![0],
            },
            IrExprKind::Call {
                func: "f".into(),
                args: vec![],
            },
            IrExprKind::Call {
                func: "f".into(),
                args: vec![0, 0],
            },
        ];
        for expr in none {
            let (descriptions, _) = with_ctx(&empty_fn(vec![instr(1, expr)]), None);
            assert!(descriptions.is_empty(), "{descriptions:?}");
        }
        let (descriptions, _) = with_ctx(
            &empty_fn(vec![instr(
                1,
                IrExprKind::Call {
                    func: "sub".into(),
                    args: vec![0, 1],
                },
            )]),
            None,
        );
        assert_eq!(descriptions, ["call sub ($0, $1) -> ($1, $0)"]);
        let (descriptions, dropped) = with_ctx(
            &empty_fn(vec![instr(
                1,
                IrExprKind::Call {
                    func: "clamp".into(),
                    args: vec![0, 1, 2],
                },
            )]),
            None,
        );
        assert!(descriptions.is_empty(), "{descriptions:?}");
        assert_eq!(dropped, 0);
    }

    #[test]
    fn builtin_call_swap_eligibility() {
        for (func, swapped) in [
            ("min", false),
            ("max", false),
            ("concat", false),
            ("append", true),
        ] {
            let (descriptions, dropped) = with_ctx(
                &empty_fn(vec![instr(
                    1,
                    IrExprKind::Call {
                        func: func.into(),
                        args: vec![0, 1],
                    },
                )]),
                None,
            );
            assert_eq!(dropped, 0, "{func}");
            if swapped {
                assert_eq!(
                    descriptions,
                    [format!("call {func} ($0, $1) -> ($1, $0)")],
                    "{func}"
                );
            } else {
                assert!(descriptions.is_empty(), "{func}: {descriptions:?}");
            }
        }
    }

    fn call_under(
        orders: &[BuiltinCallOrder],
        callees: &HashMap<String, IrFunction>,
        func: &str,
    ) -> Vec<String> {
        let body = empty_fn(vec![instr(
            1,
            IrExprKind::Call {
                func: func.into(),
                args: vec![0, 1],
            },
        )]);
        let (mutants, dropped) = enumerate_with_call_policy(
            &body,
            &crate::ir_type_ctx::IrTypeContext::default(),
            &HashMap::new(),
            &CallSwapPolicy {
                orders: orders.to_vec(),
                callees,
            },
        );
        assert_eq!(dropped, 0, "{func} {orders:?}");
        mutants.into_iter().map(|m| m.description).collect()
    }

    fn two_arg_callee(name: &str) -> HashMap<String, IrFunction> {
        let mut map = HashMap::new();
        map.insert(
            name.to_string(),
            IrFunction {
                id: "#1".into(),
                params: vec![
                    IrSlotDecl {
                        slot: 0,
                        ty: "Int".into(),
                    },
                    IrSlotDecl {
                        slot: 1,
                        ty: "Int".into(),
                    },
                ],
                return_type: "Int".into(),
                effects: "pure".into(),
                pre: None,
                post: None,
                body: vec![],
            },
        );
        map
    }

    #[test]
    fn concat_swap_follows_solver_encoding() {
        let none = HashMap::new();
        assert!(call_under(&[BuiltinCallOrder::Z3], &none, "concat").is_empty());
        assert!(call_under(&[BuiltinCallOrder::NativeCvc5], &none, "concat").is_empty());
        assert_eq!(
            call_under(&[BuiltinCallOrder::Shell], &none, "concat"),
            ["call concat ($0, $1) -> ($1, $0)"]
        );
        assert_eq!(
            call_under(&[BuiltinCallOrder::Z3], &none, "append"),
            ["call append ($0, $1) -> ($1, $0)"]
        );
        assert!(call_under(&[BuiltinCallOrder::NativeCvc5], &none, "append").is_empty());
        assert_eq!(
            call_under(&[BuiltinCallOrder::Shell], &none, "append"),
            ["call append ($0, $1) -> ($1, $0)"]
        );

        let callees = two_arg_callee("concat");
        assert_eq!(
            call_under(&[BuiltinCallOrder::Z3], &callees, "concat"),
            ["call concat ($0, $1) -> ($1, $0)"]
        );
    }

    #[test]
    fn portfolio_skips_a_swap_any_live_solver_treats_as_commutative() {
        let none = HashMap::new();
        let orders = |z3_verify, cvc5_native| {
            builtin_call_orders(
                assura_config::SolverChoice::Portfolio,
                z3_verify,
                cvc5_native,
            )
        };

        let native_only = orders(false, true);
        assert_eq!(native_only, vec![BuiltinCallOrder::NativeCvc5]);
        assert!(call_under(&native_only, &none, "append").is_empty());
        assert!(call_under(&native_only, &none, "concat").is_empty());

        let shell_only = orders(false, false);
        assert_eq!(shell_only, vec![BuiltinCallOrder::Shell]);
        assert_eq!(
            call_under(&shell_only, &none, "concat"),
            ["call concat ($0, $1) -> ($1, $0)"]
        );
        assert_eq!(
            call_under(&shell_only, &none, "append"),
            ["call append ($0, $1) -> ($1, $0)"]
        );

        let both = orders(true, true);
        assert_eq!(
            both,
            vec![BuiltinCallOrder::Z3, BuiltinCallOrder::NativeCvc5]
        );
        assert!(call_under(&both, &none, "concat").is_empty());
        assert!(call_under(&both, &none, "append").is_empty());

        let z3_and_shell = orders(true, false);
        assert_eq!(
            z3_and_shell,
            vec![BuiltinCallOrder::Z3, BuiltinCallOrder::Shell]
        );
        assert!(call_under(&z3_and_shell, &none, "concat").is_empty());
        assert_eq!(
            call_under(&z3_and_shell, &none, "append"),
            ["call append ($0, $1) -> ($1, $0)"]
        );
    }

    #[test]
    fn pred_and_construct_are_not_edited() {
        let env = point_env();
        let mut func = point_body(IrExprKind::Construct {
            type_id: "Point".into(),
            fields: vec![(0, 0)],
        });
        func.pre = Some(crate::ir::IrPred::True);
        func.post = Some(crate::ir::IrPred::False);
        let (descriptions, dropped) = with_ctx(&func, Some(&env));
        assert!(descriptions.is_empty(), "{descriptions:?}");
        assert_eq!(dropped, 0);
    }

    #[test]
    fn cap_keeps_forward_field_and_drops_call() {
        let mut body = Vec::new();
        for i in 0..7 {
            body.push(instr(
                i,
                IrExprKind::Arith {
                    op: IrArithOp::Add,
                    lhs: 0,
                    rhs: 1,
                },
            ));
        }
        body.push(instr(
            7,
            IrExprKind::Field {
                slot: 0,
                index: 2,
                name: None,
            },
        ));
        body.push(instr(
            8,
            IrExprKind::Call {
                func: "sub".into(),
                args: vec![0, 1],
            },
        ));
        let (descriptions, dropped) = with_ctx(&empty_fn(body), None);
        assert_eq!(dropped, 2);
        assert_eq!(descriptions.len(), 8);
        assert_eq!(descriptions[7], "field $0 .2 -> .3");
        assert!(!descriptions.iter().any(|d| d.contains("call sub")));
        assert!(!descriptions.iter().any(|d| d.contains(".2 -> .1")));
    }

    fn if_expr(then_block: usize, else_block: usize) -> IrExprKind {
        IrExprKind::If {
            cond: 0,
            then_block,
            else_block,
        }
    }

    fn blocks_of(ids: &[usize]) -> HashMap<usize, Vec<IrInstr>> {
        ids.iter().map(|id| (*id, Vec::new())).collect()
    }

    #[test]
    fn branch_swap_when_both_blocks_present() {
        let func = empty_fn(vec![instr(1, if_expr(1, 2))]);
        let original = func.clone();
        let blocks = blocks_of(&[1, 2]);
        let blocks_before = blocks.clone();
        let ctx = crate::ir_type_ctx::IrTypeContext::default();
        let (mutants, dropped) = enumerate_body_mutants(&func, &ctx, &blocks);
        assert_eq!(dropped, 0);
        assert_eq!(mutants.len(), 1);
        assert_eq!(
            mutants[0].description,
            "if $0 then #1 else #2 -> if $0 then #2 else #1"
        );
        assert!(matches!(
            mutants[0].function.body[0].expr,
            IrExprKind::If {
                cond: 0,
                then_block: 2,
                else_block: 1,
            }
        ));
        assert_eq!(func, original);
        assert_eq!(blocks, blocks_before);
    }

    #[test]
    fn branch_swap_skipped_when_ids_equal_or_missing() {
        let cases = [
            (if_expr(1, 1), blocks_of(&[1])),
            (if_expr(1, 2), blocks_of(&[1])),
            (if_expr(1, 2), blocks_of(&[2])),
            (if_expr(1, 2), HashMap::new()),
        ];
        for (expr, blocks) in cases {
            let (descriptions, dropped) = {
                let func = empty_fn(vec![instr(1, expr)]);
                let ctx = crate::ir_type_ctx::IrTypeContext::default();
                let (mutants, dropped) = enumerate_body_mutants(&func, &ctx, &blocks);
                (
                    mutants
                        .into_iter()
                        .map(|m| m.description)
                        .collect::<Vec<_>>(),
                    dropped,
                )
            };
            assert!(descriptions.is_empty(), "{descriptions:?}");
            assert_eq!(dropped, 0);
        }
    }

    #[test]
    fn match_and_loop_are_not_mutants() {
        let blocks = blocks_of(&[1, 2]);
        let func = empty_fn(vec![
            instr(
                1,
                IrExprKind::Match {
                    scrutinee: 0,
                    arms: vec![(IrMatchPattern::Wildcard, 1)],
                },
            ),
            instr(
                2,
                IrExprKind::Loop {
                    body_block: 1,
                    cond: 0,
                },
            ),
        ]);
        let ctx = crate::ir_type_ctx::IrTypeContext::default();
        let (mutants, dropped) = enumerate_body_mutants(&func, &ctx, &blocks);
        assert!(mutants.is_empty());
        assert_eq!(dropped, 0);
    }

    const MATCH_WILDCARD_DESC: &str =
        "match $0 { 1 => #1, _ => #2 } -> match $0 { _ => #2, 1 => #1 }";

    fn match_on(arms: Vec<(IrMatchPattern, usize)>) -> IrExprKind {
        IrExprKind::Match { scrutinee: 0, arms }
    }

    fn enumerate_one(
        expr: IrExprKind,
        blocks: &HashMap<usize, Vec<IrInstr>>,
    ) -> (Vec<BodyMutant>, u32) {
        let func = empty_fn(vec![instr(1, expr)]);
        let ctx = crate::ir_type_ctx::IrTypeContext::default();
        enumerate_body_mutants(&func, &ctx, blocks)
    }

    #[test]
    fn match_swaps_wildcard_with_specific_arm() {
        let func = empty_fn(vec![instr(
            1,
            match_on(vec![
                (IrMatchPattern::Int(1), 1),
                (IrMatchPattern::Wildcard, 2),
                (IrMatchPattern::Int(2), 3),
            ]),
        )]);
        let original = func.clone();
        let blocks = blocks_of(&[1, 2, 3]);
        let blocks_before = blocks.clone();
        let ctx = crate::ir_type_ctx::IrTypeContext::default();
        let (mutants, dropped) = enumerate_body_mutants(&func, &ctx, &blocks);
        assert_eq!(dropped, 0);
        assert_eq!(mutants.len(), 1);
        assert_eq!(mutants[0].description, MATCH_WILDCARD_DESC);
        assert!(matches!(
            &mutants[0].function.body[0].expr,
            IrExprKind::Match { scrutinee: 0, arms }
                if arms.len() == 3
                    && arms[0] == (IrMatchPattern::Wildcard, 2)
                    && arms[1] == (IrMatchPattern::Int(1), 1)
                    && arms[2] == (IrMatchPattern::Int(2), 3)
        ));
        assert_eq!(func, original);
        assert_eq!(blocks, blocks_before);
    }

    #[test]
    fn match_swap_skipped_when_ineligible() {
        let wildcard_pair = vec![(IrMatchPattern::Int(1), 1), (IrMatchPattern::Wildcard, 2)];
        let cases = [
            (
                match_on(vec![
                    (IrMatchPattern::Int(1), 1),
                    (IrMatchPattern::Wildcard, 1),
                ]),
                blocks_of(&[1]),
            ),
            (match_on(wildcard_pair.clone()), blocks_of(&[1])),
            (match_on(wildcard_pair.clone()), blocks_of(&[2])),
            (match_on(wildcard_pair), HashMap::new()),
            (
                match_on(vec![(IrMatchPattern::Wildcard, 1)]),
                blocks_of(&[1, 2]),
            ),
            (
                match_on(vec![(IrMatchPattern::Int(1), 1)]),
                blocks_of(&[1, 2]),
            ),
            (
                match_on(vec![
                    (IrMatchPattern::Int(0), 1),
                    (IrMatchPattern::Int(1), 2),
                ]),
                blocks_of(&[1, 2]),
            ),
        ];
        for (expr, blocks) in cases {
            let (mutants, dropped) = enumerate_one(expr, &blocks);
            assert!(
                mutants.is_empty(),
                "{:?}",
                mutants
                    .iter()
                    .map(|m| m.description.as_str())
                    .collect::<Vec<_>>()
            );
            assert_eq!(dropped, 0);
        }
    }

    #[test]
    fn equal_match_patterns_are_one_site() {
        let (mutants, dropped) = enumerate_one(
            match_on(vec![
                (IrMatchPattern::Int(1), 1),
                (IrMatchPattern::Int(1), 2),
            ]),
            &blocks_of(&[1, 2]),
        );
        assert_eq!(dropped, 0);
        assert_eq!(mutants.len(), 1);
        assert_eq!(
            mutants[0].description,
            "match $0 { 1 => #1, 1 => #2 } -> match $0 { 1 => #2, 1 => #1 }"
        );
        assert!(matches!(
            &mutants[0].function.body[0].expr,
            IrExprKind::Match { scrutinee: 0, arms }
                if arms.as_slice()
                    == [
                        (IrMatchPattern::Int(1), 2),
                        (IrMatchPattern::Int(1), 1),
                    ]
        ));
    }

    #[test]
    fn match_tag_overlap_follows_encode_ir_expr() {
        let present = blocks_of(&[1, 2]);
        let site = |arms: Vec<(IrMatchPattern, usize)>, description: &str| {
            let (mutants, dropped) = enumerate_one(match_on(arms), &present);
            assert_eq!(dropped, 0, "{description}");
            assert_eq!(mutants.len(), 1, "{description}");
            assert_eq!(mutants[0].description, description);
        };
        let skip = |arms: Vec<(IrMatchPattern, usize)>| {
            let (mutants, dropped) = enumerate_one(match_on(arms), &present);
            assert!(mutants.is_empty(), "{mutants:?}");
            assert_eq!(dropped, 0);
        };

        site(
            vec![
                (IrMatchPattern::Bool(false), 1),
                (IrMatchPattern::Int(0), 2),
            ],
            "match $0 { false => #1, 0 => #2 } -> match $0 { 0 => #2, false => #1 }",
        );
        site(
            vec![(IrMatchPattern::Bool(true), 1), (IrMatchPattern::Int(1), 2)],
            "match $0 { true => #1, 1 => #2 } -> match $0 { 1 => #2, true => #1 }",
        );
        skip(vec![
            (IrMatchPattern::Bool(true), 1),
            (IrMatchPattern::Int(0), 2),
        ]);
        skip(vec![
            (IrMatchPattern::Bool(false), 1),
            (IrMatchPattern::Int(1), 2),
        ]);
        skip(vec![
            (IrMatchPattern::Bool(true), 1),
            (IrMatchPattern::Bool(false), 2),
        ]);

        let tag = pattern_hash_name("arm");
        assert_ne!(tag, 0);
        assert_ne!(tag, 1);
        skip(vec![
            (IrMatchPattern::Str("arm".into()), 1),
            (IrMatchPattern::Int(0), 2),
        ]);
        site(
            vec![
                (IrMatchPattern::Str("arm".into()), 1),
                (IrMatchPattern::Int(tag), 2),
            ],
            &format!(
                "match $0 {{ \"arm\" => #1, {tag} => #2 }} -> match $0 {{ {tag} => #2, \"arm\" => #1 }}"
            ),
        );
        skip(vec![
            (IrMatchPattern::Str("a".into()), 1),
            (IrMatchPattern::Str("b".into()), 2),
        ]);
        site(
            vec![(IrMatchPattern::Wildcard, 1), (IrMatchPattern::Int(1), 2)],
            "match $0 { _ => #1, 1 => #2 } -> match $0 { 1 => #2, _ => #1 }",
        );
    }

    #[test]
    fn cap_counts_one_match_swap_in_body_order() {
        let mut body = Vec::new();
        for i in 0..7 {
            body.push(instr(
                i,
                IrExprKind::Arith {
                    op: IrArithOp::Add,
                    lhs: 0,
                    rhs: 1,
                },
            ));
        }
        body.push(instr(
            7,
            match_on(vec![
                (IrMatchPattern::Int(1), 1),
                (IrMatchPattern::Wildcard, 2),
            ]),
        ));
        body.push(instr(
            8,
            IrExprKind::Call {
                func: "sub".into(),
                args: vec![0, 1],
            },
        ));
        let blocks = blocks_of(&[1, 2]);
        let ctx = crate::ir_type_ctx::IrTypeContext::default();
        let (mutants, dropped) = enumerate_body_mutants(&empty_fn(body), &ctx, &blocks);
        let descriptions: Vec<String> = mutants.into_iter().map(|m| m.description).collect();
        assert_eq!(descriptions.len(), 8);
        assert_eq!(dropped, 1);
        assert_eq!(descriptions[7], MATCH_WILDCARD_DESC);
        assert!(!descriptions.iter().any(|d| d.contains("call")));
    }

    #[test]
    fn cap_counts_one_branch_swap_in_body_order() {
        let mut body = Vec::new();
        for i in 0..7 {
            body.push(instr(
                i,
                IrExprKind::Arith {
                    op: IrArithOp::Add,
                    lhs: 0,
                    rhs: 1,
                },
            ));
        }
        body.push(instr(7, if_expr(1, 2)));
        body.push(instr(
            8,
            IrExprKind::Call {
                func: "sub".into(),
                args: vec![0, 1],
            },
        ));
        let blocks = blocks_of(&[1, 2]);
        let ctx = crate::ir_type_ctx::IrTypeContext::default();
        let (mutants, dropped) = enumerate_body_mutants(&empty_fn(body), &ctx, &blocks);
        let descriptions: Vec<String> = mutants.into_iter().map(|m| m.description).collect();
        assert_eq!(descriptions.len(), 8);
        assert_eq!(dropped, 1);
        assert_eq!(
            descriptions[7],
            "if $0 then #1 else #2 -> if $0 then #2 else #1"
        );
        assert!(!descriptions.iter().any(|d| d.contains("call")));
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
            let opts = assura_config::VerifyOptions::for_tests();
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

        const FIELD_IR: &str = r#"
module getx {
  fn #0 : ($0: Point) -> Int ! pure
  {
    $1 = field $0 .x : Int
    $result = load $1 : Int
  }
}
"#;

        const CALL_IR: &str = r#"
module subc {
  fn #0 : ($0: Int, $1: Int) -> Int ! pure
  {
    $2 = call sub ($0, $1) : Int
    $result = load $2 : Int
  }
}
"#;

        const SUB_HELPER: &str = r#"
module subhelper {
  fn #0 : ($0: Int, $1: Int) -> Int ! pure
  {
    $2 = arith sub $0 $1 : Int
    $result = load $2 : Int
  }
}
"#;

        fn verify_ir(
            source: &str,
            ir: &str,
            name: &str,
            callee: Option<(&str, &str)>,
        ) -> Vec<VerificationResult> {
            let typed = crate::test_util::typecheck_ok(source);
            let mut loaded = crate::LoadedVerifyExtras::from_ir_text(ir, name).expect("ir parses");
            if let Some((key, helper)) = callee {
                let module = crate::ir::parse_ir_module(helper).expect("helper parses");
                loaded
                    .ir_map
                    .insert(key.to_string(), module.functions[0].clone());
            }
            crate::Verifier::new(&typed)
                .with_extras(&loaded)
                .apply_options(assura_config::VerifyOptions::for_tests())
                .verify()
        }

        #[test]
        fn tight_field_kills_sibling_swap() {
            let results = verify_ir(
                "type Point {\n  x: Int\n  y: Int\n}\ncontract GetX {\n  input(p: Point)\n  output(result: Int)\n  ensures { result == p.x }\n}\n",
                FIELD_IR,
                "GetX",
                None,
            );
            let weak = ensures_weak_spec(&results);
            assert!(
                !weak.iter().any(|d| d == "field $0 .x -> .y"),
                "tight field ensures must kill the swap, got {results:?}"
            );
            assert!(
                results.iter().any(|r| {
                    matches!(r, VerificationResult::Verified { clause_desc, .. } if clause_desc.ends_with("::ensures"))
                }),
                "original field ensures should verify, got {results:?}"
            );
        }

        #[test]
        fn loose_field_survives_sibling_swap() {
            let results = verify_ir(
                "type Point {\n  x: Int\n  y: Int\n}\ncontract GetX {\n  input(p: Point)\n  output(result: Int)\n  requires { p.x >= 0 }\n  requires { p.y >= 0 }\n  ensures { result >= 0 }\n}\n",
                FIELD_IR,
                "GetX",
                None,
            );
            let weak = ensures_weak_spec(&results);
            assert!(
                weak.iter().any(|d| d == "field $0 .x -> .y"),
                "loose field ensures should survive, got {results:?}"
            );
            let json = results
                .iter()
                .find(|r| r.clause_desc().ends_with("::ensures"))
                .expect("ensures row")
                .to_json_value();
            assert_eq!(json["status"], "verified");
        }

        #[test]
        fn tight_call_kills_argument_swap() {
            let results = verify_ir(
                "contract SubC {\n  input(x: Int, y: Int)\n  output(result: Int)\n  ensures { result == x - y }\n}\n",
                CALL_IR,
                "SubC",
                Some(("sub", SUB_HELPER)),
            );
            let weak = ensures_weak_spec(&results);
            assert!(
                !weak.iter().any(|d| d == "call sub ($0, $1) -> ($1, $0)"),
                "tight call ensures must kill the swap, got {results:?}"
            );
            assert!(
                results.iter().any(|r| {
                    matches!(r, VerificationResult::Verified { clause_desc, .. } if clause_desc.ends_with("::ensures"))
                }),
                "original call ensures should verify, got {results:?}"
            );
        }

        #[test]
        fn loose_call_survives_argument_swap() {
            let results = verify_ir(
                "contract SubC {\n  input(x: Int, y: Int)\n  output(result: Int)\n  requires { x == y }\n  requires { x >= 0 }\n  ensures { result >= 0 }\n}\n",
                CALL_IR,
                "SubC",
                Some(("sub", SUB_HELPER)),
            );
            let weak = ensures_weak_spec(&results);
            assert!(
                weak.iter().any(|d| d == "call sub ($0, $1) -> ($1, $0)"),
                "loose call ensures should survive, got {results:?}"
            );
        }

        const PICK_IR: &str = r#"
module pick {
  fn #0 : ($0: Int) -> Int ! pure
  {
    $1 = if $0 then #1 else #2 : Int
    $result = load $1 : Int
  }
  fn #1 : ($0: Int) -> Int ! pure
  {
    $result = const 1 : Int
  }
  fn #2 : ($0: Int) -> Int ! pure
  {
    $result = const 0 : Int
  }
}
"#;

        const BRANCH_DESC: &str = "if $0 then #1 else #2 -> if $0 then #2 else #1";

        #[test]
        fn tight_branch_kills_block_swap() {
            let results = verify_ir(
                "contract Pick {\n  input(x: Int)\n  output(result: Int)\n  requires { x >= 1 }\n  ensures { result == 1 }\n}\n",
                PICK_IR,
                "Pick",
                None,
            );
            let weak = ensures_weak_spec(&results);
            assert!(
                !weak.iter().any(|d| d == BRANCH_DESC),
                "tight branch ensures must kill the swap, got {results:?}"
            );
            assert!(
                results.iter().any(|r| {
                    matches!(r, VerificationResult::Verified { clause_desc, mutation_dropped, .. } if clause_desc.ends_with("::ensures") && *mutation_dropped == 0)
                }),
                "original branch ensures should verify, got {results:?}"
            );
        }

        #[test]
        fn loose_branch_survives_block_swap() {
            let results = verify_ir(
                "contract Pick {\n  input(x: Int)\n  output(result: Int)\n  requires { x >= 1 }\n  ensures { result >= 0 }\n}\n",
                PICK_IR,
                "Pick",
                None,
            );
            let weak = ensures_weak_spec(&results);
            assert!(
                weak.iter().any(|d| d == BRANCH_DESC),
                "loose branch ensures should survive, got {results:?}"
            );
            let json = results
                .iter()
                .find(|r| r.clause_desc().ends_with("::ensures"))
                .expect("ensures row")
                .to_json_value();
            assert_eq!(json["status"], "verified");
        }

        const MATCH_PICK_IR: &str = r#"
module matchpick {
  fn #0 : ($0: Int) -> Int ! pure
  {
    $1 = match $0 { 1 => #1, _ => #2 } : Int
    $result = load $1 : Int
  }
  fn #1 : ($0: Int) -> Int ! pure
  {
    $result = const 1 : Int
  }
  fn #2 : ($0: Int) -> Int ! pure
  {
    $result = const 0 : Int
  }
}
"#;

        #[test]
        fn tight_match_kills_wildcard_swap() {
            let results = verify_ir(
                "contract MatchPick {\n  input(x: Int)\n  output(result: Int)\n  requires { x == 1 }\n  ensures { result == 1 }\n}\n",
                MATCH_PICK_IR,
                "MatchPick",
                None,
            );
            let weak = ensures_weak_spec(&results);
            assert!(
                weak.is_empty(),
                "tight match ensures must kill the swap, got {results:?}"
            );
            assert!(
                results.iter().any(|r| {
                    matches!(
                        r,
                        VerificationResult::Verified {
                            clause_desc,
                            mutation_dropped,
                            ..
                        } if clause_desc.ends_with("::ensures") && *mutation_dropped == 0
                    )
                }),
                "original match ensures should verify, got {results:?}"
            );
        }

        #[test]
        fn loose_match_survives_wildcard_swap() {
            let results = verify_ir(
                "contract MatchPick {\n  input(x: Int)\n  output(result: Int)\n  requires { x == 1 }\n  ensures { result >= 0 }\n}\n",
                MATCH_PICK_IR,
                "MatchPick",
                None,
            );
            let weak = ensures_weak_spec(&results);
            assert_eq!(weak, vec![MATCH_WILDCARD_DESC.to_string()]);
            let json = results
                .iter()
                .find(|r| r.clause_desc().ends_with("::ensures"))
                .expect("ensures row")
                .to_json_value();
            assert_eq!(json["status"], "verified");
            let listed = json["weak_spec"].as_array().expect("weak_spec");
            assert!(listed.iter().any(|v| v == MATCH_WILDCARD_DESC));
            assert!(
                results.iter().any(|r| {
                    matches!(
                        r,
                        VerificationResult::Verified {
                            clause_desc,
                            mutation_dropped,
                            ..
                        } if clause_desc.ends_with("::ensures") && *mutation_dropped == 0
                    )
                }),
                "loose match dropped count, got {results:?}"
            );
        }
    }
}
