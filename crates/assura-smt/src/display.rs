//! Verification output formatting and display helpers.
//!
//! Provides functions for printing verification results grouped by
//! contract/service/function, formatting counterexamples, and printing
//! declaration summaries. All output functions write to a `&mut dyn Write`
//! so callers can direct output to stdout, stderr, or any other sink.

use std::io::Write;

use assura_ast::{
    BindDecl, ClauseKind, ContractDecl, DeclVisitor, ExternDecl, FnDef, ServiceDecl, SourceFile,
    walk_decls,
};
use assura_types::TypedFile;

use crate::VerificationResult;

// ---------------------------------------------------------------------------
// Verification output helpers
// ---------------------------------------------------------------------------

/// Extract the contract/service/function name prefix from a clause description.
///
/// Clause descriptions have the form `"ContractName::clause_kind"`,
/// `"ServiceName.OpName::clause_kind"`, or `"ContractName: feature"`.
pub fn clause_owner(clause_desc: &str) -> &str {
    let name = if let Some((name, _)) = clause_desc.split_once("::") {
        name
    } else if let Some((name, _)) = clause_desc.split_once(':') {
        name
    } else {
        clause_desc
    };
    name.trim()
}

/// Truncate a display name for terminal/JSON safety (hostile or generated ids).
///
/// Keeps the first `max_chars` Unicode scalar values and appends `…` when
/// truncated. Used for verification grouping and vacuous-check listings.
pub fn truncate_display_name(name: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = name.chars().count();
    if count <= max_chars {
        name.to_string()
    } else {
        let head: String = name.chars().take(max_chars).collect();
        format!("{head}…")
    }
}

/// Parenthetical notes after a verified clause.
///
/// Same text as single-file grouped output: vacuous, each weak-spec
/// survivor, then the mutation cap when sites were not checked.
pub fn verified_clause_notes(
    vacuous_reason: Option<&str>,
    weak_spec: &[String],
    mutation_dropped: u32,
) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(reason) = vacuous_reason {
        notes.push(format!("(vacuous: {reason})"));
    }
    for desc in weak_spec {
        notes.push(format!("(weak spec: {desc})"));
    }
    if mutation_dropped > 0 {
        notes.push(format!(
            "(mutation: {mutation_dropped} sites not checked, cap {})",
            crate::policy::mutation::MUTATION_CAP
        ));
    }
    notes
}

/// Write verification results grouped by contract/service/function name.
///
/// The `indent` parameter controls the base indentation level. Each nested
/// level adds two more spaces. For example, with `indent = "  "`:
///
/// ```text
///   ContractName:
///     ensures              ... verified
///     invariant            ... COUNTEREXAMPLE
///       | x = 42
/// ```
pub fn write_grouped_verification(
    w: &mut dyn Write,
    results: &[VerificationResult],
    indent: &str,
) -> std::io::Result<()> {
    write_grouped_verification_with_cores(w, results, indent, false)
}

/// Like [`write_grouped_verification`], but optionally prints unsat cores.
pub fn write_grouped_verification_with_cores(
    w: &mut dyn Write,
    results: &[VerificationResult],
    indent: &str,
    show_cores: bool,
) -> std::io::Result<()> {
    let mut groups: Vec<(String, Vec<&VerificationResult>)> = Vec::new();

    for vr in results {
        let desc = match vr {
            VerificationResult::Verified { clause_desc, .. }
            | VerificationResult::Counterexample { clause_desc, .. }
            | VerificationResult::Timeout { clause_desc }
            | VerificationResult::Unknown { clause_desc, .. } => clause_desc.as_str(),
        };
        let owner = clause_owner(desc).to_string();

        if let Some(group) = groups.iter_mut().find(|(name, _)| *name == owner) {
            group.1.push(vr);
        } else {
            groups.push((owner, vec![vr]));
        }
    }

    for (owner, results) in &groups {
        let owner_disp = truncate_display_name(owner, 64);
        writeln!(w, "{indent}{owner_disp}:")?;
        for vr in results {
            match vr {
                VerificationResult::Verified {
                    clause_desc,
                    unsat_core,
                    vacuous_reason,
                    weak_spec,
                    mutation_dropped,
                } => {
                    let kind = clause_desc.split("::").nth(1).unwrap_or(clause_desc);
                    let kind = truncate_display_name(kind, 32);
                    writeln!(w, "{indent}  {kind:<20} ... verified")?;
                    for note in verified_clause_notes(
                        vacuous_reason.as_deref(),
                        weak_spec,
                        *mutation_dropped,
                    ) {
                        writeln!(w, "{indent}    {note}")?;
                    }
                    if show_cores
                        && let Some(core) = unsat_core
                        && !core.is_empty()
                    {
                        writeln!(w, "{indent}    unsat core: {}", core.join(", "))?;
                    }
                }
                VerificationResult::Counterexample {
                    clause_desc,
                    model,
                    counter_model,
                } => {
                    let kind = clause_desc.split("::").nth(1).unwrap_or(clause_desc);
                    let kind = truncate_display_name(kind, 32);
                    writeln!(w, "{indent}  {kind:<20} ... COUNTEREXAMPLE")?;
                    for line in format_counterexample_lines(counter_model, model) {
                        writeln!(w, "{indent}    {line}")?;
                    }
                }
                VerificationResult::Timeout { clause_desc } => {
                    let kind = clause_desc.split("::").nth(1).unwrap_or(clause_desc);
                    let kind = truncate_display_name(kind, 32);
                    writeln!(w, "{indent}  {kind:<20} ... timeout")?;
                }
                VerificationResult::Unknown {
                    clause_desc,
                    reason,
                } => {
                    let kind = clause_desc.split("::").nth(1).unwrap_or(clause_desc);
                    let kind = truncate_display_name(kind, 32);
                    let tag = if crate::is_known_smt_limitation(reason) {
                        "skipped"
                    } else {
                        "unknown"
                    };
                    writeln!(w, "{indent}  {kind:<20} ... {tag} ({reason})")?;
                }
            }
        }
    }

    Ok(())
}

/// Format a counterexample for human-readable display.
///
/// If a structured `CounterexampleModel` is available, display clean
/// `name = value` pairs. Otherwise fall back to the raw Z3 model string.
pub fn format_counterexample_lines(
    counter_model: &Option<crate::CounterexampleModel>,
    model: &str,
) -> Vec<String> {
    if let Some(cm) = counter_model
        && !cm.variables.is_empty()
    {
        let mut lines = Vec::new();
        // Separate input variables from result/output variables.
        // Deduplicate display names: extraction can yield both `result` and
        // `__result` cleaned to the same label.
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for (name, value) in &cm.variables {
            // CounterexampleModel variables already carry clean display names
            // (stripped by counterexample_display_name at extraction time).
            let clean_value = clean_z3_value(value);
            // `result` and `__result` both display as `result`. The later
            // assignment is the contract binding (the earlier one is often
            // the unconstrained `__result` slot, which prints as 0).
            if !seen.insert(name.clone()) {
                let bucket = if name == "result" || name.starts_with("result") {
                    &mut outputs
                } else {
                    &mut inputs
                };
                if let Some(existing) = bucket.iter_mut().find(|(n, _)| n == name) {
                    existing.1 = clean_value;
                }
                continue;
            }
            if name == "result" || name.starts_with("result") {
                outputs.push((name.clone(), clean_value));
            } else {
                inputs.push((name.clone(), clean_value));
            }
        }
        if !inputs.is_empty() {
            let pairs: Vec<String> = inputs.iter().map(|(n, v)| format!("{n} = {v}")).collect();
            lines.push(format!("| {}", pairs.join(", ")));
        }
        if !outputs.is_empty() {
            for (name, value) in &outputs {
                lines.push(format!("| {name} = {value}"));
            }
        }
        return lines;
    }
    // Fallback: parse raw Z3 model into variable assignments.
    // The raw model contains lines like `name -> value` and multi-line
    // `name -> {\n  value\n}` blocks. Parse them into clean pairs.
    let mut lines = Vec::new();
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut current_name: Option<String> = None;
    let mut block_lines: Vec<String> = Vec::new();
    let mut in_block = false;

    for line in model.lines() {
        let trimmed = line.trim();
        if in_block {
            if trimmed == "}" {
                // End of block: join inner lines as the value
                let value = block_lines.join(" ");
                if let Some(name) = current_name.take() {
                    // Skip internal encoder temporaries; keep `result` (`__result`) visible.
                    if !crate::encode_atom_policy::is_requires_track_noise(&name, &value)
                        && crate::encode_atom_policy::is_counterexample_user_var(&name)
                    {
                        let clean_name =
                            crate::encode_atom_policy::counterexample_display_name(&name)
                                .to_string();
                        pairs.push((clean_name, clean_z3_value(&value)));
                    }
                }
                block_lines.clear();
                in_block = false;
            } else {
                block_lines.push(trimmed.to_string());
            }
        } else if let Some((name, rest)) = trimmed.split_once(" -> ") {
            let rest = rest.trim();
            if rest == "{" {
                // Start of multi-line block
                current_name = Some(name.to_string());
                in_block = true;
            } else {
                // Single-line assignment
                let name = name.trim();
                if !crate::encode_atom_policy::is_requires_track_noise(name, rest)
                    && crate::encode_atom_policy::is_counterexample_user_var(name)
                {
                    let clean_name =
                        crate::encode_atom_policy::counterexample_display_name(name).to_string();
                    pairs.push((clean_name, clean_z3_value(rest)));
                }
            }
        }
    }

    if pairs.is_empty() {
        // Could not parse; show raw model lines
        return model.lines().map(|l| format!("| {l}")).collect();
    }

    // Format parsed pairs as clean counterexample
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    for (name, value) in &pairs {
        if name == "result" || name.starts_with("result") {
            outputs.push((name.clone(), value.clone()));
        } else {
            inputs.push((name.clone(), value.clone()));
        }
    }
    if !inputs.is_empty() {
        let formatted: Vec<String> = inputs.iter().map(|(n, v)| format!("{n} = {v}")).collect();
        lines.push(format!("| {}", formatted.join(", ")));
    }
    for (name, value) in &outputs {
        lines.push(format!("| {name} = {value}"));
    }
    lines
}

/// How far from a named integer bound still gets a human annotation.
///
/// `u64::MAX - 29` is the zip-crate counterexample. 32 covers that gap.
/// The slack applies only to 32-bit and 64-bit bounds. The same gap
/// around `i8::MAX` would annotate ordinary values such as 99.
const BOUNDARY_WINDOW: i128 = 32;

/// Clean up Z3 value formatting for human display.
///
/// Handles several Z3 output patterns:
/// - `(- N)` negative numbers -> `-N`
/// - Multi-line `{\n  value\n}` blocks -> just the inner value
/// - `(/ p q)` rationals -> `p/q`
/// - integers on a width bound, within [`BOUNDARY_WINDOW`] of one, or an
///   exact power of two at 2^8 or above get a parenthetical note
///
/// The raw digits stay in the string. Human lines and the A05100 summary
/// use this. JSON `variables` keep the solver text and do not.
pub fn clean_z3_value(value: &str) -> String {
    annotate_integer_boundary(clean_z3_value_inner(value))
}

fn clean_z3_value_inner(value: &str) -> String {
    let v = value.trim();
    // Z3 outputs negative numbers as `(- N)`, convert to `-N`
    if v.starts_with("(- ") && v.ends_with(')') {
        let inner = v[3..v.len() - 1].trim();
        return format!("-{inner}");
    }
    // Z3 rational output: `(/ p q)` -> `p/q`
    if v.starts_with("(/ ") && v.ends_with(')') {
        let inner = &v[3..v.len() - 1];
        if let Some((p, q)) = inner.split_once(' ') {
            return format!("{}/{}", p.trim(), q.trim());
        }
    }
    // Multi-line block: `{\n  value\n}` -> extract the value
    if v.starts_with('{') && v.ends_with('}') {
        let inner = v[1..v.len() - 1].trim();
        if !inner.is_empty() {
            return clean_z3_value_inner(inner);
        }
    }
    v.to_string()
}

struct NamedBound {
    label: &'static str,
    value: i128,
}

fn named_integer_bounds() -> &'static [NamedBound] {
    &[
        NamedBound {
            label: "i8::MIN",
            value: i8::MIN as i128,
        },
        NamedBound {
            label: "i8::MAX",
            value: i8::MAX as i128,
        },
        NamedBound {
            label: "u8::MAX",
            value: u8::MAX as i128,
        },
        NamedBound {
            label: "i16::MIN",
            value: i16::MIN as i128,
        },
        NamedBound {
            label: "i16::MAX",
            value: i16::MAX as i128,
        },
        NamedBound {
            label: "u16::MAX",
            value: u16::MAX as i128,
        },
        NamedBound {
            label: "i32::MIN",
            value: i32::MIN as i128,
        },
        NamedBound {
            label: "i32::MAX",
            value: i32::MAX as i128,
        },
        NamedBound {
            label: "u32::MAX",
            value: u32::MAX as i128,
        },
        NamedBound {
            label: "i64::MIN",
            value: i64::MIN as i128,
        },
        NamedBound {
            label: "i64::MAX",
            value: i64::MAX as i128,
        },
        NamedBound {
            label: "u64::MAX",
            value: u64::MAX as i128,
        },
    ]
}

fn parse_decimal_i128(text: &str) -> Option<i128> {
    let (neg, digits) = if let Some(rest) = text.strip_prefix('-') {
        (true, rest)
    } else {
        (false, text)
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let magnitude: i128 = digits.parse().ok()?;
    if neg {
        magnitude.checked_neg()
    } else {
        Some(magnitude)
    }
}

fn boundary_note(n: i128) -> Option<String> {
    let bounds = named_integer_bounds();
    for bound in bounds {
        if n == bound.value {
            return Some(bound.label.to_string());
        }
    }
    if let Some(note) = power_of_two_note(n) {
        return Some(note);
    }
    let mut nearest: Option<(u128, &'static str, i128)> = None;
    for bound in bounds {
        let Some(delta) = n.checked_sub(bound.value) else {
            continue;
        };
        if !near_window_applies(bound.label) {
            continue;
        }
        let distance = delta.unsigned_abs();
        if distance == 0 || distance > u128::try_from(BOUNDARY_WINDOW).unwrap_or(u128::MAX) {
            continue;
        }
        match nearest {
            Some((best, _, _)) if distance >= best => {}
            _ => nearest = Some((distance, bound.label, delta)),
        }
    }
    if let Some((_, label, delta)) = nearest {
        if delta > 0 {
            return Some(format!("{label} + {delta}"));
        }
        return Some(format!("{label} - {}", -delta));
    }
    None
}

fn near_window_applies(label: &str) -> bool {
    matches!(
        label,
        "i32::MIN" | "i32::MAX" | "u32::MAX" | "i64::MIN" | "i64::MAX" | "u64::MAX"
    )
}

fn power_of_two_note(n: i128) -> Option<String> {
    if n < 256 {
        return None;
    }
    let magnitude = u128::try_from(n).ok()?;
    if !magnitude.is_power_of_two() {
        return None;
    }
    Some(format!("2^{}", magnitude.trailing_zeros()))
}

fn annotate_integer_boundary(cleaned: String) -> String {
    let Some(n) = parse_decimal_i128(&cleaned) else {
        return cleaned;
    };
    match boundary_note(n) {
        Some(note) => format!("{cleaned}  ({note})"),
        None => cleaned,
    }
}

/// Collect names of all contracts, services, and extern fns that could
/// potentially have verifiable clauses.
///
/// Uses [`DeclVisitor`] so new `Decl` variants only need an arm in `walk_decl`,
/// not another open-coded match here.
pub fn collect_contract_names(file: &SourceFile) -> Vec<String> {
    struct VerifiableNames(Vec<String>);

    impl DeclVisitor for VerifiableNames {
        fn visit_contract(&mut self, c: &ContractDecl) {
            self.0.push(c.name.clone());
        }
        fn visit_service(&mut self, s: &ServiceDecl) {
            self.0.push(s.name.clone());
        }
        fn visit_extern(&mut self, ex: &ExternDecl) {
            if ex
                .clauses
                .iter()
                .any(|cl| matches!(cl.kind, ClauseKind::Ensures | ClauseKind::Invariant))
            {
                self.0.push(ex.name.clone());
            }
        }
        fn visit_fn_def(&mut self, f: &FnDef) {
            if f.clauses.iter().any(|cl| {
                matches!(
                    cl.kind,
                    ClauseKind::Ensures | ClauseKind::Invariant | ClauseKind::Decreases
                )
            }) {
                self.0.push(f.name.clone());
            }
        }
        fn visit_bind(&mut self, b: &BindDecl) {
            if b.clauses
                .iter()
                .any(|cl| matches!(cl.kind, ClauseKind::Ensures | ClauseKind::Invariant))
            {
                self.0.push(b.name.clone());
            }
        }
    }

    let mut v = VerifiableNames(Vec::new());
    walk_decls(&mut v, &file.decls);
    v.0
}

/// Dispatch pending decrease checks from the type checker to the SMT solver.
///
/// The type checker identifies recursive calls where syntactic checking is
/// inconclusive and returns `PendingDecreaseCheck` entries. This function
/// sends each one to `verify_decrease()` and returns the results as
/// `VerificationResult`s that can be merged with the main verification output.
pub fn dispatch_decrease_checks(typed: &TypedFile) -> Vec<VerificationResult> {
    use assura_ast::Spanned;
    typed
        .pending_decrease_checks
        .iter()
        .map(|check| {
            let desc = format!("{}::decreases({})", check.fn_name, "termination");
            let preconditions: Vec<_> = check
                .preconditions
                .iter()
                .map(|e| Spanned::no_span(e.clone()))
                .collect();
            let measure = Spanned::no_span(check.measure_expr.clone());
            let call_arg = Spanned::no_span(check.call_arg.clone());
            crate::verify_decrease(&preconditions, &measure, &call_arg, desc)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CounterexampleModel;

    #[test]
    fn clause_owner_reads_single_colon_feature_names() {
        assert_eq!(clause_owner("Foo::ensures"), "Foo");
        assert_eq!(clause_owner("Pay.charge::ensures"), "Pay.charge");
        assert_eq!(clause_owner("Foo: monotonic"), "Foo");
        assert_eq!(clause_owner("Foo: monotonic (body)"), "Foo");
    }

    #[test]
    fn duplicate_result_keeps_the_later_binding() {
        let model = CounterexampleModel {
            variables: vec![
                ("result".to_string(), "0".to_string()),
                ("x".to_string(), "10".to_string()),
                ("result".to_string(), "10".to_string()),
            ],
        };
        let lines = format_counterexample_lines(&Some(model), "");
        let text = lines.join("\n");
        assert!(text.contains("x = 10"), "{text}");
        assert!(text.contains("result = 10"), "{text}");
        assert!(!text.contains("result = 0"), "{text}");
    }

    #[test]
    fn truncate_display_name_short_unchanged() {
        assert_eq!(truncate_display_name("SafeDiv", 64), "SafeDiv");
    }

    #[test]
    fn truncate_display_name_long_gets_ellipsis() {
        let long = "x".repeat(100);
        let out = truncate_display_name(&long, 64);
        assert_eq!(out.chars().count(), 65); // 64 + …
        assert!(out.ends_with('…'));
        assert!(out.starts_with("xxxx"));
    }

    #[test]
    fn test_clean_z3_value_negative_number() {
        assert_eq!(clean_z3_value("(- 5)"), "-5");
    }

    #[test]
    fn test_clean_z3_value_large_negative() {
        assert_eq!(clean_z3_value("(- 42)"), "-42");
    }

    #[test]
    fn test_clean_z3_value_positive_number() {
        assert_eq!(clean_z3_value("5"), "5");
    }

    #[test]
    fn test_clean_z3_value_zero() {
        assert_eq!(clean_z3_value("0"), "0");
    }

    #[test]
    fn test_clean_z3_value_with_whitespace() {
        assert_eq!(clean_z3_value("  42  "), "42");
    }

    #[test]
    fn test_clean_z3_value_negative_with_whitespace() {
        assert_eq!(clean_z3_value("  (- 7)  "), "-7");
    }

    #[test]
    fn test_clean_z3_value_non_numeric() {
        assert_eq!(clean_z3_value("true"), "true");
    }

    #[test]
    fn boundary_annotation_exact_u64_max() {
        let raw = u64::MAX.to_string();
        assert_eq!(clean_z3_value(&raw), format!("{raw}  (u64::MAX)"));
    }

    #[test]
    fn boundary_annotation_near_u64_max() {
        let raw = (u64::MAX - 29).to_string();
        assert_eq!(clean_z3_value(&raw), format!("{raw}  (u64::MAX - 29)"));
    }

    #[test]
    fn boundary_annotation_outside_window_stays_raw() {
        let raw = (u64::MAX - BOUNDARY_WINDOW as u64 - 1).to_string();
        assert_eq!(clean_z3_value(&raw), raw);
    }

    #[test]
    fn boundary_annotation_small_number_unchanged() {
        assert_eq!(clean_z3_value("42"), "42");
        assert_eq!(clean_z3_value("0"), "0");
        assert_eq!(clean_z3_value("1"), "1");
        // Inside the numeric window of i8::MAX, but that slack is not applied.
        assert_eq!(clean_z3_value("99"), "99");
    }

    #[test]
    fn boundary_annotation_power_of_two() {
        assert_eq!(clean_z3_value("4294967296"), "4294967296  (2^32)");
    }

    #[test]
    fn boundary_annotation_shows_on_the_human_line() {
        let hdr = (u64::MAX - 29).to_string();
        let model = CounterexampleModel {
            variables: vec![
                ("extra_field_length".to_string(), "0".to_string()),
                ("hdr_start".to_string(), hdr.clone()),
            ],
        };
        let lines = format_counterexample_lines(&Some(model), "");
        let text = lines.join("\n");
        assert!(
            text.contains(&format!("hdr_start = {hdr}  (u64::MAX - 29)")),
            "{text}"
        );
        assert!(text.contains("extra_field_length = 0"), "{text}");
        assert!(!text.contains("extra_field_length = 0  ("), "{text}");
    }

    #[test]
    fn test_counterexample_with_inputs() {
        let model = CounterexampleModel {
            variables: vec![
                ("x".to_string(), "42".to_string()),
                ("y".to_string(), "(- 3)".to_string()),
            ],
        };
        let lines = format_counterexample_lines(&Some(model), "raw model");
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("x = 42"));
        assert!(lines[0].contains("y = -3"));
    }

    #[test]
    fn test_counterexample_with_result() {
        let model = CounterexampleModel {
            variables: vec![
                ("a".to_string(), "10".to_string()),
                ("result".to_string(), "(- 1)".to_string()),
            ],
        };
        let lines = format_counterexample_lines(&Some(model), "raw model");
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("a = 10"));
        assert!(lines[1].contains("result = -1"));
    }

    #[test]
    fn test_counterexample_dedupes_duplicate_result_names() {
        // Extraction can emit both `result` and a cleaned `__result` as `result`.
        let model = CounterexampleModel {
            variables: vec![
                ("x".to_string(), "1".to_string()),
                ("result".to_string(), "0".to_string()),
                ("result".to_string(), "0".to_string()),
            ],
        };
        let lines = format_counterexample_lines(&Some(model), "raw");
        let joined = lines.join(" ");
        assert_eq!(
            joined.matches("result =").count(),
            1,
            "duplicate result lines: {lines:?}"
        );
    }

    #[test]
    fn test_counterexample_empty_model_fallback() {
        let model = CounterexampleModel { variables: vec![] };
        let raw = "x = 0\ny = -1";
        let lines = format_counterexample_lines(&Some(model), raw);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("x = 0"));
        assert!(lines[1].contains("y = -1"));
    }

    #[test]
    fn test_counterexample_none_model() {
        let raw = "some raw model output";
        let lines = format_counterexample_lines(&None, raw);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("some raw model output"));
    }

    #[test]
    fn test_counterexample_multiline_raw() {
        let raw = "line 1\nline 2\nline 3";
        let lines = format_counterexample_lines(&None, raw);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "| line 1");
        assert_eq!(lines[1], "| line 2");
        assert_eq!(lines[2], "| line 3");
    }

    #[test]
    fn test_counterexample_clean_display_names() {
        // CounterexampleModel variables now carry pre-cleaned display names
        // (cleaned by counterexample_display_name at extraction time).
        let model = CounterexampleModel {
            variables: vec![("x".to_string(), "99".to_string())],
        };
        let lines = format_counterexample_lines(&Some(model), "");
        assert!(lines[0].contains("x = 99"));
    }

    #[test]
    fn test_clause_owner_simple() {
        assert_eq!(clause_owner("SafeDivide::ensures"), "SafeDivide");
    }

    #[test]
    fn test_clause_owner_service_op() {
        assert_eq!(
            clause_owner("OrderService.pay::requires"),
            "OrderService.pay"
        );
    }

    #[test]
    fn test_clause_owner_no_separator() {
        assert_eq!(clause_owner("standalone"), "standalone");
    }

    #[test]
    fn test_write_grouped_verified() {
        let results = vec![VerificationResult::verified("Foo::ensures")];
        let mut buf = Vec::new();
        write_grouped_verification(&mut buf, &results, "  ").unwrap();
        let output = String::from_utf8(buf).unwrap();
        assert!(output.contains("Foo:"));
        assert!(output.contains("ensures"));
        assert!(output.contains("verified"));
    }

    #[test]
    fn test_write_grouped_counterexample() {
        let results = vec![VerificationResult::Counterexample {
            clause_desc: "Bar::invariant".to_string(),
            model: "x = 0".to_string(),
            counter_model: None,
        }];
        let mut buf = Vec::new();
        write_grouped_verification(&mut buf, &results, "").unwrap();
        let output = String::from_utf8(buf).unwrap();
        assert!(output.contains("Bar:"));
        assert!(output.contains("COUNTEREXAMPLE"));
    }

    #[test]
    fn test_write_grouped_timeout() {
        let results = vec![VerificationResult::Timeout {
            clause_desc: "Baz::ensures".to_string(),
        }];
        let mut buf = Vec::new();
        write_grouped_verification(&mut buf, &results, "").unwrap();
        let output = String::from_utf8(buf).unwrap();
        assert!(output.contains("timeout"));
    }

    #[test]
    fn test_write_grouped_unknown() {
        let inconclusive = vec![VerificationResult::Unknown {
            clause_desc: "Qux::requires".to_string(),
            reason: "non-linear arithmetic".to_string(),
        }];
        let mut buf = Vec::new();
        write_grouped_verification(&mut buf, &inconclusive, "").unwrap();
        let output = String::from_utf8(buf).unwrap();
        assert!(
            output.contains("unknown"),
            "inconclusive Unknown must say unknown: {output}"
        );
        assert!(
            !output.contains("skipped"),
            "inconclusive Unknown must not say skipped: {output}"
        );
        assert!(output.contains("non-linear arithmetic"), "{output}");

        let limitation = crate::KNOWN_SMT_LIMITATION_MARKER;
        assert!(crate::is_known_smt_limitation(limitation));
        let skipped = vec![VerificationResult::Unknown {
            clause_desc: "Qux::requires".to_string(),
            reason: limitation.to_string(),
        }];
        let mut buf = Vec::new();
        write_grouped_verification(&mut buf, &skipped, "").unwrap();
        let output = String::from_utf8(buf).unwrap();
        assert!(
            output.contains("skipped"),
            "known limitation must say skipped: {output}"
        );
        assert!(output.contains(limitation), "{output}");
    }

    #[test]
    fn test_write_grouped_multiple_same_owner() {
        let results = vec![
            VerificationResult::verified("C::requires"),
            VerificationResult::verified("C::ensures"),
        ];
        let mut buf = Vec::new();
        write_grouped_verification(&mut buf, &results, "").unwrap();
        let output = String::from_utf8(buf).unwrap();
        assert_eq!(output.matches("C:").count(), 1);
        assert!(output.contains("requires"));
        assert!(output.contains("ensures"));
    }
}
