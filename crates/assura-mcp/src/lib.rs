//! MCP (Model Context Protocol) server for Assura.
//!
//! Exposes Assura compiler tools (check, infer, explain, type_map) as MCP
//! tools so AI agents can call them directly via structured JSON-RPC.

use rmcp::{
    ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
};
use serde::Deserialize;

// ---------------------------------------------------------------------------
// Tool parameter types
// ---------------------------------------------------------------------------

/// Parameters for the `check` MCP tool (parse + type-check + verify).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CheckParams {
    /// Assura source code to verify (inline). Provide either `source` or `file`.
    #[serde(default)]
    pub source: Option<String>,
    /// Path to an .assura file. Provide either `source` or `file`.
    #[serde(default)]
    pub file: Option<String>,
}

/// Parameters for the `infer` MCP tool (infer contracts from Rust source).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct InferParams {
    /// Rust source code to infer contracts from (inline). Provide either `source` or `file`.
    #[serde(default)]
    pub source: Option<String>,
    /// Path to a Rust (.rs) file. Provide either `source` or `file`.
    #[serde(default)]
    pub file: Option<String>,
}

/// Parameters for the `explain` MCP tool (explain an error code).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ExplainParams {
    /// Assura error code to explain (e.g. "A03001").
    pub code: String,
}

/// Parameters for the `type_map` MCP tool (Rust type -> Assura type mapping).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TypeMapParams {
    /// Rust type to map to an Assura type (e.g. "Vec<Option<i64>>").
    pub rust_type: String,
}

/// Parameters for the `ir_prompt` MCP tool (AI Implementation IR generation prompt).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct IrPromptParams {
    /// Assura source (inline). Provide either `source` or `file`.
    #[serde(default)]
    pub source: Option<String>,
    /// Path to an .assura file. Provide either `source` or `file`.
    #[serde(default)]
    pub file: Option<String>,
    /// Declaration name (required when the file has multiple verification jobs).
    #[serde(default)]
    pub decl: Option<String>,
    /// Pattern overlay: auto, identity, arithmetic, length-copy, call-chain, bounds-check, field-access
    #[serde(default = "default_ir_pattern")]
    pub pattern: String,
}

fn default_ir_pattern() -> String {
    "auto".into()
}

/// Parameters for the `ir_verify` MCP tool (AI verification loop).
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct IrVerifyParams {
    /// Assura contract source (inline). Provide either `source` or `file`.
    #[serde(default)]
    pub source: Option<String>,
    /// Path to an .assura contract file. Provide either `source` or `file`.
    #[serde(default)]
    pub file: Option<String>,
    /// Implementation IR source text (inline). Provide either `ir` or `ir_file`.
    #[serde(default)]
    pub ir: Option<String>,
    /// Path to an .ir file. Provide either `ir` or `ir_file`.
    #[serde(default)]
    pub ir_file: Option<String>,
    /// Contract name when the file has more than one `contract` (same as `assura_ir_prompt`).
    #[serde(default)]
    pub decl: Option<String>,
}

// ---------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------

/// MCP server exposing Assura compiler tools to AI agents.
#[derive(Debug, Clone)]
pub struct AssuraMcpServer {
    #[expect(dead_code)]
    tool_router: ToolRouter<Self>,
}

impl AssuraMcpServer {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }
}

impl Default for AssuraMcpServer {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Tool implementations
// ---------------------------------------------------------------------------

#[tool_router]
impl AssuraMcpServer {
    #[tool(
        description = "Parse, type-check, and verify an Assura contract. Returns structured diagnostics and verification results. Provide either `source` (inline code) or `file` (path to .assura file)."
    )]
    fn assura_check(&self, Parameters(params): Parameters<CheckParams>) -> String {
        let (source, filename) = match resolve_source_with_path(params.source, params.file) {
            Ok(v) => v,
            Err(e) => return tool_path_error_json(e),
        };
        let result = run_check_pipeline(&source, &filename);
        serde_json::to_string_pretty(&result).unwrap_or_default()
    }

    #[tool(
        description = "Infer skeleton Assura contracts from Rust source code. Provide either `source` (inline Rust) or `file` (path to .rs file)."
    )]
    fn assura_infer(&self, Parameters(params): Parameters<InferParams>) -> String {
        let source = match resolve_source(params.source, params.file) {
            Ok(s) => s,
            Err(e) => return tool_path_error_json(e),
        };
        infer_contracts_report(&source)
    }

    #[tool(
        description = "Explain an Assura error code. Returns the error name, description, example, and suggested fix."
    )]
    fn assura_explain(&self, Parameters(params): Parameters<ExplainParams>) -> String {
        match assura_diagnostics::explain(&params.code) {
            Some(info) => {
                let result = serde_json::json!({
                    "code": info.code,
                    "name": info.name,
                    "description": info.description,
                    "example": info.example,
                    "fix": info.fix,
                });
                serde_json::to_string_pretty(&result).unwrap_or_default()
            }
            None => {
                let message = unknown_error_code_message(&params.code);
                serde_json::json!({
                    "error": format!("Unknown error code: {}", params.code),
                    "did_you_mean": suggest_error_code(&params.code),
                    "message": message,
                })
                .to_string()
            }
        }
    }

    #[tool(
        description = "Map a Rust type to the equivalent Assura type (e.g. Vec<i64> -> List<Int>)."
    )]
    fn assura_type_map(&self, Parameters(params): Parameters<TypeMapParams>) -> String {
        let assura_type = assura_codegen::type_map::rust_type_to_assura(&params.rust_type);
        serde_json::json!({
            "rust_type": params.rust_type,
            "assura_type": assura_type,
        })
        .to_string()
    }

    #[tool(
        description = "Render an AI prompt to generate Implementation IR (.ir sidecar) for an Assura contract. Provide `source` or `file`, optional `decl`, and `pattern` (auto by default)."
    )]
    fn assura_ir_prompt(&self, Parameters(params): Parameters<IrPromptParams>) -> String {
        match render_ir_prompt_tool(params) {
            Ok(json) => json,
            Err(e) if is_tool_path_error(&e) => tool_path_error_json(e),
            Err(e) => tool_error_json(e, "PROMPT_FAILED"),
        }
    }

    #[tool(
        description = "Verify an Implementation IR against an Assura contract using SMT solvers (Z3/CVC5). Returns per-clause verification results with counterexamples and progress tracking. The core tool for the AI verification loop: generate IR, submit for verification, and read feedback. Stop when there is no Counterexample. Unknown is acceptable because some features are not encoded in SMT; do not keep rewriting the IR because a clause is Unknown. Provide contract via `source`/`file` and IR via `ir`/`ir_file`. When the file has more than one contract, pass `decl` (same names as `assura_ir_prompt`) so IR is not checked against the first contract only."
    )]
    fn assura_ir_verify(&self, Parameters(params): Parameters<IrVerifyParams>) -> String {
        let contract = match resolve_source_with_path(params.source, params.file) {
            Ok((s, _)) => s,
            Err(e) => return tool_path_error_json(e),
        };
        let ir = match resolve_source_with_path_fields(
            params.ir,
            params.ir_file,
            "ir",
            "ir_file",
            "inline IR",
        ) {
            Ok((s, _)) => s,
            Err(e) => return tool_path_error_json(e),
        };
        let config = assura_config::CompilerConfig::default();
        let result = assura_pipeline::verify_ir_for_contract(
            &contract,
            &ir,
            &config,
            params.decl.as_deref(),
        );
        serde_json::to_string_pretty(&result).unwrap_or_default()
    }
}

#[tool_handler]
impl ServerHandler for AssuraMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(
            "Assura contract-first AI-native language tools. Use assura_check to verify \
                 contracts, assura_infer to generate contracts from Rust code, assura_ir_prompt \
                 to generate Implementation IR prompts, assura_ir_verify to verify IR \
                 implementations against contracts (AI verification loop), assura_explain to \
                 look up error codes, and assura_type_map to convert Rust types.",
        )
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn resolve_source(inline: Option<String>, file: Option<String>) -> Result<String, String> {
    resolve_source_with_path(inline, file).map(|(s, _)| s)
}

const PATH_NOT_ALLOWED: &str = "path not allowed";
/// Shown with `PATH_NOT_ALLOWED`. Must not include the requested path:
/// missing files and escapes share one message so existence is not leaked.
const PATH_NOT_ALLOWED_MESSAGE: &str =
    "file must be inside the server working directory and use a .assura, .rs, or .ir name";

/// True when `err` came from `resolve_source` / jail, not an IR compile failure.
fn is_tool_path_error(err: &str) -> bool {
    err == PATH_NOT_ALLOWED
        || err == SOURCE_TOO_LARGE
        || err == SOURCE_NOT_UTF8
        || err.starts_with("Provide either")
}

/// JSON tools wrap jail/path errors so agents can branch on `success`
/// instead of parsing a bare string.
fn tool_error_json(err: String, error_kind: &str) -> String {
    let mut body = serde_json::json!({
        "success": false,
        "error": err,
        "error_kind": error_kind,
    });
    if error_kind == "PATH_NOT_ALLOWED" {
        body["message"] = serde_json::Value::String(PATH_NOT_ALLOWED_MESSAGE.to_string());
    }
    body.to_string()
}

fn tool_path_error_json(err: String) -> String {
    let error_kind = if err == PATH_NOT_ALLOWED {
        "PATH_NOT_ALLOWED"
    } else if err == SOURCE_TOO_LARGE {
        "SOURCE_TOO_LARGE"
    } else if err == SOURCE_NOT_UTF8 {
        "SOURCE_NOT_UTF8"
    } else if err.starts_with("Provide either") {
        "MISSING_SOURCE"
    } else {
        "RESOLVE_FAILED"
    };
    tool_error_json(err, error_kind)
}
/// Same 16 MiB cap as CLI `read_source_arg` / `MAX_SOURCE_BYTES`.
const MAX_SOURCE_BYTES: u64 = 16 * 1024 * 1024;
const SOURCE_TOO_LARGE: &str = "source exceeds maximum size";
const SOURCE_NOT_UTF8: &str = "source is not valid UTF-8";

fn source_len_allowed(len: u64) -> Result<(), String> {
    if len > MAX_SOURCE_BYTES {
        Err(SOURCE_TOO_LARGE.into())
    } else {
        Ok(())
    }
}

/// Read a jailed path, taking at most `max` bytes. `max` is overridable in tests.
fn read_capped_source(path: &std::path::Path, max: u64) -> Result<String, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| PATH_NOT_ALLOWED.to_string())?;
    let mut buf = Vec::new();
    file.take(max.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| PATH_NOT_ALLOWED.to_string())?;
    if buf.len() as u64 > max {
        return Err(SOURCE_TOO_LARGE.into());
    }
    String::from_utf8(buf).map_err(|_| SOURCE_NOT_UTF8.to_string())
}

fn is_allowed_source_ext(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("assura")
                || ext.eq_ignore_ascii_case("rs")
                || ext.eq_ignore_ascii_case("ir")
        })
}

/// Requested path and post-canonicalize target must both be allowed sources.
fn jailed_canon_allowed(requested: &std::path::Path, canon: &std::path::Path) -> bool {
    is_allowed_source_ext(requested) && is_allowed_source_ext(canon)
}

/// Strip Windows `\\?\` / `\\?\UNC\` prefixes so `starts_with` is prefix-safe.
fn strip_verbatim_prefix(path: &std::path::Path) -> std::path::PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        if let Some(unc) = rest.strip_prefix(r"UNC\") {
            return std::path::PathBuf::from(format!(r"\\{unc}"));
        }
        return std::path::PathBuf::from(rest);
    }
    path.to_path_buf()
}

fn path_is_inside(path: &std::path::Path, root: &std::path::Path) -> bool {
    strip_verbatim_prefix(path).starts_with(strip_verbatim_prefix(root))
}

fn read_jailed_source(path: &str) -> Result<String, String> {
    let requested = std::path::Path::new(path);
    if !is_allowed_source_ext(requested) {
        return Err(PATH_NOT_ALLOWED.into());
    }

    let cwd = std::env::current_dir()
        .and_then(|p| p.canonicalize())
        .map_err(|_| PATH_NOT_ALLOWED.to_string())?;

    let candidate = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        cwd.join(requested)
    };

    let canon = candidate
        .canonicalize()
        .map_err(|_| PATH_NOT_ALLOWED.to_string())?;
    if !path_is_inside(&canon, &cwd) {
        return Err(PATH_NOT_ALLOWED.into());
    }
    if !jailed_canon_allowed(requested, &canon) {
        return Err(PATH_NOT_ALLOWED.into());
    }

    read_capped_source(&canon, MAX_SOURCE_BYTES)
}

fn resolve_source_with_path(
    inline: Option<String>,
    file: Option<String>,
) -> Result<(String, String), String> {
    resolve_source_with_path_fields(inline, file, "source", "file", "inline code")
}

fn resolve_source_with_path_fields(
    inline: Option<String>,
    file: Option<String>,
    inline_field: &str,
    file_field: &str,
    inline_desc: &str,
) -> Result<(String, String), String> {
    match (inline, file) {
        (Some(s), _) => {
            source_len_allowed(s.len() as u64)?;
            Ok((s, "<inline>".into()))
        }
        (None, Some(path)) => {
            let content = read_jailed_source(&path)?;
            Ok((content, path))
        }
        (None, None) => Err(format!(
            "Provide either `{inline_field}` ({inline_desc}) or `{file_field}` (path)"
        )),
    }
}

/// Local copy: published MCP must not call unpublished diagnostics helpers.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (m, n) = (a.len(), b.len());
    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for (i, row) in dp.iter_mut().enumerate().take(m + 1) {
        row[0] = i;
    }
    for (j, val) in dp[0].iter_mut().enumerate().take(n + 1) {
        *val = j;
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            dp[i][j] = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
        }
    }
    dp[m][n]
}

fn did_you_mean<'a>(input: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let input_l = input.to_ascii_lowercase();
    let input_len = input.chars().count();
    let threshold = match input_len {
        0..=2 => 1,
        3..=5 => 2,
        _ => 3,
    };
    let mut best: Option<(&'a str, usize)> = None;
    for cand in candidates {
        let dist = edit_distance(&input_l, &cand.to_ascii_lowercase());
        if dist == 0 {
            return Some(*cand);
        }
        if dist <= threshold
            && dist < input_len
            && best.is_none_or(|(_, best_dist)| dist < best_dist)
        {
            best = Some((*cand, dist));
        }
    }
    best.map(|(c, _)| c)
}

fn suggest_error_code(code: &str) -> Option<&'static str> {
    let catalog = assura_diagnostics::error_catalog();
    let codes: Vec<&str> = catalog.iter().map(|i| i.code).collect();
    did_you_mean(code, &codes)
}

fn unknown_error_code_message(code: &str) -> String {
    match suggest_error_code(code) {
        Some(hint) => format!("Unknown error code: {code}\ndid you mean {hint}?"),
        None => format!("Unknown error code: {code}"),
    }
}

fn run_check_pipeline(source: &str, filename: &str) -> assura_pipeline::PipelineResult {
    assura_pipeline::run_at(source, filename)
}

fn render_ir_prompt_tool(params: IrPromptParams) -> Result<String, String> {
    let (source, filename) = resolve_source_with_path(params.source, params.file)?;
    let pattern = params
        .pattern
        .parse::<assura_smt::IrPromptPattern>()
        .map_err(|()| {
            format!(
                "unknown pattern '{}': expected auto, identity, arithmetic, length-copy, \
             call-chain, bounds-check, or field-access",
                params.pattern
            )
        })?;

    let output = assura_pipeline::compile(
        &source,
        &filename,
        &assura_config::CompilerConfig::default(),
    );
    if output.has_errors {
        return Err(output
            .diagnostics
            .iter()
            .map(|d| d.to_string())
            .collect::<Vec<_>>()
            .join("\n"));
    }
    let typed = output
        .typed
        .ok_or_else(|| "type check produced no TypedFile".to_string())?;

    let path = std::path::Path::new(&filename);
    let contexts = assura_smt::ir_prompt_contexts_for_typed(&typed, Some(path));
    let jobs: Vec<_> = if let Some(ref name) = params.decl {
        let filtered: Vec<_> = contexts
            .into_iter()
            .filter(|c| &c.decl_name == name)
            .collect();
        if filtered.is_empty() {
            return Err(format!("no verification job named '{name}'"));
        }
        filtered
    } else if contexts.len() == 1 {
        contexts
    } else if contexts.is_empty() {
        Vec::new()
    } else {
        let names: Vec<_> = contexts.iter().map(|c| c.decl_name.as_str()).collect();
        return Err(format!(
            "file has {} verifiable declarations; pass `decl` to select one: {}",
            names.len(),
            names.join(", ")
        ));
    };

    if jobs.is_empty() {
        return Err("no verifiable declarations in file".into());
    }

    let suggested = jobs
        .first()
        .map(assura_smt::suggest_ir_pattern)
        .map(|p| p.as_str().to_string());
    let resolved_pattern = jobs.first().map(|ctx| {
        assura_smt::resolve_ir_pattern(ctx, pattern)
            .as_str()
            .to_string()
    });

    let prompts: Vec<serde_json::Value> = jobs
        .iter()
        .map(|ctx| {
            serde_json::json!({
                "decl": ctx.decl_name,
                "pattern": assura_smt::resolve_ir_pattern(ctx, pattern).as_str(),
                "prompt": assura_smt::render_ir_prompt(ctx, pattern),
            })
        })
        .collect();

    serde_json::to_string_pretty(&serde_json::json!({
        "file": filename,
        "suggested_pattern": suggested,
        "resolved_pattern": resolved_pattern,
        "prompts": prompts,
    }))
    .map_err(|e| e.to_string())
}

/// JSON envelope for `assura_infer` (same vacuous fields as `assura_check`).
fn infer_contracts_report(source: &str) -> String {
    let text = infer_contracts_from_rust(source);
    let vacuous = text.trim().is_empty() || text == "No public function signatures found.";
    serde_json::to_string_pretty(&serde_json::json!({
        "success": true,
        "vacuous": vacuous,
        "vacuous_reason": if vacuous {
            Some("no functions to infer")
        } else {
            None
        },
        "text": text,
    }))
    .unwrap_or_default()
}

/// Lightweight contract inference from Rust source text.
fn infer_contracts_from_rust(source: &str) -> String {
    // Use the full assura-rust-analyzer parser (syn-based) instead of naive
    // line-by-line scanning. This handles multi-line signatures, generics,
    // impl blocks, and doc comment annotations.
    match assura_rust_analyzer::parse_rust_source(source) {
        Ok(items) if !items.is_empty() => {
            let mut output = String::new();
            for item in &items {
                let label = match &item.kind {
                    assura_rust_analyzer::AnnotatedItemKind::Function { name, .. } => {
                        format!("fn {name}")
                    }
                    assura_rust_analyzer::AnnotatedItemKind::Struct { name, .. } => {
                        format!("struct {name}")
                    }
                    assura_rust_analyzer::AnnotatedItemKind::ImplBlock { self_type, .. } => {
                        format!("impl {self_type}")
                    }
                };
                output.push_str(&format!("// {label} (line {})\n", item.line));
                for r in &item.contract.requires {
                    output.push_str(&format!("//   @requires {}\n", r.body));
                }
                for e in &item.contract.ensures {
                    output.push_str(&format!("//   @{} {}\n", e.kind.as_str(), e.body));
                }
                output.push('\n');
            }
            output
        }
        Ok(_) => {
            // No annotated items found; fall back to function signature extraction
            extract_function_signatures(source)
        }
        Err(_) => {
            // syn parse failed; fall back to function signature extraction
            extract_function_signatures(source)
        }
    }
}

/// Fallback: extract function signatures from Rust source using simple parsing.
fn extract_function_signatures(source: &str) -> String {
    let mut output = String::new();
    for line in source.lines() {
        let trimmed = line.trim();
        let after_fn = if let Some(rest) = trimmed.strip_prefix("pub fn ") {
            rest
        } else if let Some(rest) = trimmed.strip_prefix("fn ") {
            rest
        } else {
            continue;
        };
        let name = after_fn
            .split(|c: char| c == '(' || c == '<' || c.is_whitespace())
            .next()
            .unwrap_or("unknown");
        if name.is_empty() {
            continue;
        }

        let params_str = after_fn
            .find('(')
            .and_then(|start| {
                after_fn[start + 1..]
                    .find(')')
                    .map(|end| &after_fn[start + 1..start + 1 + end])
            })
            .unwrap_or("");

        let ret = after_fn
            .find("->")
            .map(|i| {
                let rest = after_fn[i + 2..].trim();
                let end = rest.find(['{', ';']).unwrap_or(rest.len());
                rest[..end].trim()
            })
            .unwrap_or("()");

        let assura_ret = assura_codegen::type_map::rust_type_to_assura(ret);
        // Emit real Assura clause syntax (not pseudo `input:` / `requires:` lines).
        output.push_str(&format!("contract {name} {{\n"));

        let mut inputs = Vec::new();
        for param in params_str.split(',') {
            let param = param.trim();
            if param.is_empty() || param.starts_with("&self") || param == "self" {
                continue;
            }
            if let Some((pname, ptype)) = param.split_once(':') {
                let pname = pname.trim();
                let ptype = assura_codegen::type_map::rust_type_to_assura(ptype.trim());
                inputs.push(format!("{pname}: {ptype}"));
            }
        }
        if inputs.is_empty() {
            output.push_str("    input()\n");
        } else {
            output.push_str(&format!("    input({})\n", inputs.join(", ")));
        }
        if assura_ret != "Unit" && assura_ret != "()" {
            output.push_str(&format!("    output(result: {assura_ret})\n"));
        }
        output.push_str("    // Add requires/ensures before treating this as verified.\n");
        output.push_str("}\n\n");
    }
    if output.is_empty() {
        "No public function signatures found.".into()
    } else {
        output
    }
}

/// Start the MCP server on stdio. Called by `assura mcp`.
pub async fn run_mcp_server() -> Result<(), Box<dyn std::error::Error>> {
    use rmcp::{ServiceExt, transport::stdio};
    let server = AssuraMcpServer::new();
    let service = server.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // -----------------------------------------------------------------------
    // resolve_source tests
    // -----------------------------------------------------------------------

    #[test]
    fn resolve_source_inline() {
        let result = resolve_source(Some("contract Foo {}".into()), None);
        assert_eq!(result.unwrap(), "contract Foo {}");
    }

    #[test]
    fn resolve_source_inline_overrides_file() {
        let result = resolve_source(Some("inline".into()), Some("/nonexistent".into()));
        assert_eq!(result.unwrap(), "inline");
    }

    #[test]
    fn resolve_source_missing_file() {
        let result = resolve_source(None, Some("/this/does/not/exist.assura".into()));
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "path not allowed");
    }

    #[test]
    fn resolve_source_neither() {
        let result = resolve_source(None, None);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Provide either"));
    }

    #[test]
    fn resolve_source_real_file() {
        // Build path relative to workspace root
        let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let demo = workspace.join("tests/fixtures/test_basic.assura");
        let cwd = std::env::current_dir().expect("cwd");
        let cwd_canon = cwd.canonicalize().expect("canon cwd");
        let demo_canon = demo.canonicalize().expect("canon demo");
        let staged = cwd.join(format!(
            "assura_mcp_real_file_{}.assura",
            std::process::id()
        ));
        let (path, cleanup) = if path_is_inside(&demo_canon, &cwd_canon) {
            (demo, false)
        } else {
            std::fs::copy(&demo, &staged).expect("stage test_basic.assura under cwd");
            (staged, true)
        };
        let result = resolve_source(None, Some(path.to_string_lossy().into()));
        if cleanup {
            let _ = std::fs::remove_file(&path);
        }
        assert!(
            result.is_ok(),
            "should read test_basic.assura: {:?}",
            result.err()
        );
        let content = result.unwrap();
        assert!(
            content.contains("contract"),
            "demo file should contain contracts"
        );
    }

    #[test]
    fn resolve_source_rejects_absolute_path_outside_cwd() {
        let outside = std::env::temp_dir().join("assura_mcp_jail_outside.assura");
        std::fs::write(&outside, "secret contract body\n").expect("write outside probe");
        let result = resolve_source(None, Some(outside.to_string_lossy().into()));
        let _ = std::fs::remove_file(&outside);
        assert!(
            result.is_err(),
            "absolute path outside cwd must be rejected"
        );
        assert_eq!(result.unwrap_err(), "path not allowed");
    }

    #[test]
    fn resolve_source_rejects_parent_escape() {
        let cwd = std::env::current_dir().expect("cwd");
        let outside = cwd
            .parent()
            .expect("cwd parent")
            .join("assura_mcp_jail_escape.assura");
        std::fs::write(&outside, "escaped secret\n").expect("write escape probe");
        let result = resolve_source(None, Some("../assura_mcp_jail_escape.assura".into()));
        let _ = std::fs::remove_file(&outside);
        assert!(result.is_err(), "../ escape must be rejected");
        assert_eq!(result.unwrap_err(), "path not allowed");
    }

    #[test]
    fn resolve_source_rejects_disallowed_extensions() {
        for name in [".env", "notes.txt", "secret.TXT", "config.ENV"] {
            let result = resolve_source(None, Some(name.into()));
            assert!(result.is_err(), "{name} must be rejected");
            assert_eq!(
                result.unwrap_err(),
                "path not allowed",
                "{name} must not leak existence or contents"
            );
        }
    }

    #[test]
    fn jailed_canon_allowed_rejects_symlink_target_with_disallowed_ext() {
        assert!(
            !jailed_canon_allowed(
                std::path::Path::new("leak.rs"),
                std::path::Path::new(".env")
            ),
            "cwd-local leak.rs pointing at .env must be rejected"
        );
        assert!(
            !jailed_canon_allowed(
                std::path::Path::new("leak.rs"),
                std::path::Path::new("secrets.toml")
            ),
            "cwd-local leak.rs pointing at secrets.toml must be rejected"
        );
    }

    #[test]
    fn jailed_canon_allowed_allows_rs_to_rs() {
        assert!(jailed_canon_allowed(
            std::path::Path::new("lib.rs"),
            std::path::Path::new("src/lib.rs")
        ));
    }

    #[test]
    fn resolve_source_rejects_symlink_to_disallowed_ext() {
        let pid = std::process::id();
        let secret = format!("assura_mcp_secret_{pid}.env");
        let leak = format!("assura_mcp_leak_{pid}.rs");
        std::fs::write(&secret, "SUPERSECRET=1\n").expect("write .env probe");
        let link_ok = {
            #[cfg(windows)]
            {
                std::os::windows::fs::symlink_file(&secret, &leak).is_ok()
            }
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(&secret, &leak).is_ok()
            }
        };
        if !link_ok {
            let _ = std::fs::remove_file(&secret);
            // File symlinks need privilege (Windows Developer Mode). The
            // jailed_canon_allowed helper test still covers the ext check.
            return;
        }
        let result = resolve_source(None, Some(leak.clone()));
        let _ = std::fs::remove_file(&leak);
        let _ = std::fs::remove_file(&secret);
        assert!(result.is_err(), "symlink to .env must be rejected");
        assert_eq!(result.unwrap_err(), PATH_NOT_ALLOWED);
    }

    #[test]
    fn resolve_source_allows_relative_assura_under_cwd() {
        let name = format!("assura_mcp_jail_ok_{}.assura", std::process::id());
        std::fs::write(&name, "contract JailOk {}\n").expect("write cwd probe");
        let result = resolve_source(None, Some(name.clone()));
        let _ = std::fs::remove_file(&name);
        assert!(
            result.is_ok(),
            "relative .assura under cwd must work: {:?}",
            result.err()
        );
        assert!(result.unwrap().contains("JailOk"));
    }

    #[test]
    fn source_len_allowed_matches_16_mib_cap() {
        assert_eq!(MAX_SOURCE_BYTES, 16 * 1024 * 1024);
        assert!(source_len_allowed(MAX_SOURCE_BYTES).is_ok());
        assert_eq!(
            source_len_allowed(MAX_SOURCE_BYTES + 1).unwrap_err(),
            SOURCE_TOO_LARGE
        );
    }

    #[test]
    fn read_capped_source_rejects_over_max_without_leaking_body() {
        let name = format!("assura_mcp_oversize_{}.assura", std::process::id());
        std::fs::write(&name, "secret contract body that must not leak\n").expect("write probe");
        let result = read_capped_source(std::path::Path::new(&name), 4);
        let _ = std::fs::remove_file(&name);
        assert!(result.is_err(), "over-cap file must be rejected");
        let err = result.unwrap_err();
        assert_eq!(err, SOURCE_TOO_LARGE);
        assert!(
            !err.contains("secret"),
            "size error must not include file body: {err}"
        );
    }

    #[test]
    fn read_capped_source_allows_under_max() {
        let name = format!("assura_mcp_size_ok_{}.assura", std::process::id());
        std::fs::write(&name, "ok\n").expect("write probe");
        let result = read_capped_source(std::path::Path::new(&name), 16);
        let _ = std::fs::remove_file(&name);
        assert_eq!(result.unwrap(), "ok\n");
    }

    #[test]
    fn read_capped_source_rejects_when_more_than_max_bytes_present() {
        let name = format!("assura_mcp_cap_take_{}.assura", std::process::id());
        std::fs::write(&name, "0123456789abcdef").expect("write probe");
        let result = read_capped_source(std::path::Path::new(&name), 8);
        let _ = std::fs::remove_file(&name);
        assert!(result.is_err(), "more than max bytes must be rejected");
        assert_eq!(result.unwrap_err(), SOURCE_TOO_LARGE);
    }

    #[test]
    fn read_capped_source_invalid_utf8_is_not_path_not_allowed() {
        let name = format!("assura_mcp_badutf8_{}.assura", std::process::id());
        std::fs::write(&name, [0xff, 0xfe, 0xfd]).expect("write probe");
        let result = read_capped_source(std::path::Path::new(&name), 16);
        let _ = std::fs::remove_file(&name);
        let err = result.expect_err("invalid UTF-8 must fail");
        assert_ne!(
            err, PATH_NOT_ALLOWED,
            "invalid UTF-8 must not be reported as PATH_NOT_ALLOWED"
        );
        assert!(
            err.to_ascii_lowercase().contains("utf-8"),
            "expected a UTF-8 error, got {err}"
        );
    }

    #[test]
    fn resolve_source_rejects_oversize_inline() {
        let too_big = MAX_SOURCE_BYTES.saturating_add(1);
        // Avoid allocating 16 MiB: the length check is what resolve_source uses.
        assert_eq!(source_len_allowed(too_big).unwrap_err(), SOURCE_TOO_LARGE);
    }

    // -----------------------------------------------------------------------
    // run_check_pipeline tests
    // -----------------------------------------------------------------------

    #[test]
    fn check_pipeline_valid_contract() {
        let source = "contract Add {\n  input(a: Int, b: Int)\n  output(result: Int)\n  requires { a >= 0 }\n  ensures { result >= a }\n}\n";
        let result = run_check_pipeline(source, "<inline>");
        assert!(
            result.parse_errors.is_empty(),
            "should have no parse errors"
        );
        assert!(
            result.declarations.contains(&"contract Add".to_string()),
            "should list Add declaration"
        );
    }

    #[test]
    fn check_pipeline_empty_source() {
        let result = run_check_pipeline("", "<inline>");
        // Empty source should parse cleanly (no declarations, no errors)
        assert!(
            result.parse_errors.is_empty(),
            "empty source should produce no parse errors, got: {:?}",
            result.parse_errors
        );
        assert!(
            result.declarations.is_empty(),
            "empty source should produce no declarations, got: {:?}",
            result.declarations
        );
    }

    #[test]
    fn check_pipeline_multiple_declarations() {
        let source = r#"
contract Foo {
    input(x: Int)
    output(result: Int)
    ensures { result > 0 }
}

contract Bar {
    input(y: Bool)
    output(result: Bool)
    ensures { result == y }
}
"#;
        let result = run_check_pipeline(source, "<inline>");
        assert!(result.parse_errors.is_empty());
        assert!(
            result.declarations.len() >= 2,
            "should have at least 2 declarations"
        );
        assert!(result.declarations.contains(&"contract Foo".to_string()));
        assert!(result.declarations.contains(&"contract Bar".to_string()));
    }

    #[test]
    fn ir_prompt_tool_renders_for_inline_contract() {
        let json = render_ir_prompt_tool(IrPromptParams {
            source: Some(
                "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n"
                    .into(),
            ),
            file: None,
            decl: None,
            pattern: "auto".into(),
        })
        .expect("prompt should render");
        assert!(json.contains("Instruction reference"));
        assert!(json.contains("Echo"));
        assert!(json.contains("pattern"));
    }

    #[test]
    fn check_pipeline_verification_results() {
        let source = "contract Simple {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n";
        let result = run_check_pipeline(source, "<inline>");
        // Should have at least one verification entry
        assert!(
            !result.verification.is_empty(),
            "should produce verification results"
        );
        // Each entry should have a status
        for entry in &result.verification {
            assert!(
                ["verified", "counterexample", "timeout", "unknown"]
                    .contains(&entry.status.as_str()),
                "invalid status: {}",
                entry.status
            );
        }
    }

    #[test]
    fn check_pipeline_serializes_to_json() {
        let source = "contract Test {\n  input(x: Int)\n  output(result: Int)\n  ensures { result >= 0 }\n}\n";
        let result = run_check_pipeline(source, "<inline>");
        let json_str = serde_json::to_string(&result).expect("result should serialize to JSON");
        assert!(json_str.contains("\"success\""));
        assert!(json_str.contains("\"declarations\""));
    }

    // -----------------------------------------------------------------------
    // infer_contracts_from_rust tests
    // -----------------------------------------------------------------------

    #[test]
    fn infer_from_basic_function() {
        let source = "pub fn add(a: i64, b: i64) -> i64 { a + b }";
        let result = infer_contracts_from_rust(source);
        assert!(
            result.contains("contract add"),
            "should contain contract name"
        );
        assert!(
            result.contains("input(a: Int, b: Int)"),
            "should emit Assura input(...) syntax, got: {result}"
        );
        assert!(
            result.contains("output(result: Int)"),
            "should emit Assura output(...) syntax, got: {result}"
        );
        assert!(
            !result.contains("requires { true }"),
            "infer must not emit tautology requires {{ true }}, got: {result}"
        );
        assert!(
            !result.contains("ensures { true }"),
            "infer must not emit tautology ensures {{ true }}, got: {result}"
        );
        // Must parse as real Assura (not pseudo-syntax).
        let pipe = run_check_pipeline(&result, "<infer>");
        assert!(
            pipe.parse_errors.is_empty(),
            "inferred contract must parse: {:?}",
            pipe.parse_errors
        );
    }

    #[test]
    fn infer_from_private_function() {
        let source = "fn helper(x: i64) -> bool { x > 0 }";
        let result = infer_contracts_from_rust(source);
        assert!(
            result.contains("contract helper"),
            "should infer private fns too"
        );
    }

    #[test]
    fn infer_skips_non_functions() {
        let source = "struct Foo { x: i32 }\nimpl Foo { }";
        let result = infer_contracts_from_rust(source);
        assert_eq!(result, "No public function signatures found.");
    }

    #[test]
    fn infer_multiple_functions() {
        let source = "pub fn foo(a: i64) -> i64 { a }\npub fn bar(b: bool) -> bool { b }";
        let result = infer_contracts_from_rust(source);
        assert!(result.contains("contract foo"));
        assert!(result.contains("contract bar"));
    }

    #[test]
    fn infer_skips_self_params() {
        let source = "pub fn method(&self, x: i64) -> i64 { x }";
        let result = infer_contracts_from_rust(source);
        assert!(result.contains("contract method"));
        assert!(!result.contains("self"), "should skip self param");
    }

    #[test]
    fn infer_empty_source() {
        let result = infer_contracts_from_rust("");
        assert_eq!(result, "No public function signatures found.");
    }

    // -----------------------------------------------------------------------
    // Server creation tests
    // -----------------------------------------------------------------------

    #[test]
    fn server_creates_without_panic() {
        let server = AssuraMcpServer::new();
        let info = server.get_info();
        assert!(
            info.instructions.is_some(),
            "new() server should have instructions"
        );
    }

    #[test]
    fn server_default_creates_without_panic() {
        let server = AssuraMcpServer::default();
        let info = server.get_info();
        assert!(
            info.instructions.is_some(),
            "default() server should have instructions"
        );
    }

    #[test]
    fn server_info_has_tools() {
        let server = AssuraMcpServer::new();
        let info = server.get_info();
        assert!(
            info.instructions.is_some(),
            "server should have instructions"
        );
        let instructions = info.instructions.unwrap();
        assert!(
            instructions.contains("assura_check"),
            "instructions should mention check tool"
        );
    }

    // -----------------------------------------------------------------------
    // Tool dispatch tests (via direct method calls)
    // -----------------------------------------------------------------------

    #[test]
    fn tool_check_inline_source() {
        let server = AssuraMcpServer::new();
        let params = CheckParams {
            source: Some("contract X { ensures { true } }".into()),
            file: None,
        };
        let result = server.assura_check(Parameters(params));
        assert!(
            result.contains("\"success\""),
            "should return JSON with success field"
        );
        assert!(result.contains("contract X"), "should list declaration");
    }

    #[test]
    fn tool_check_empty_source_reports_vacuous() {
        let server = AssuraMcpServer::new();
        let params = CheckParams {
            source: Some(String::new()),
            file: None,
        };
        let result = server.assura_check(Parameters(params));
        let v: serde_json::Value =
            serde_json::from_str(&result).unwrap_or_else(|e| panic!("JSON: {e}\n{result}"));
        assert_eq!(v["success"], true, "{v}");
        assert_eq!(v["vacuous"], true, "empty check must report vacuous: {v}");
    }

    #[test]
    fn tool_check_requires_only_reports_vacuous() {
        let server = AssuraMcpServer::new();
        let params = CheckParams {
            source: Some("contract T {\n  requires { true }\n}".into()),
            file: None,
        };
        let result = server.assura_check(Parameters(params));
        let v: serde_json::Value =
            serde_json::from_str(&result).unwrap_or_else(|e| panic!("JSON: {e}\n{result}"));
        assert_eq!(v["success"], true, "{v}");
        assert_eq!(
            v["vacuous"], true,
            "requires-only check must report vacuous: {v}"
        );
    }

    #[test]
    fn tool_explain_known_code() {
        let server = AssuraMcpServer::new();
        let params = ExplainParams {
            code: "A03001".into(),
        };
        let result = server.assura_explain(Parameters(params));
        assert!(result.contains("A03001"), "should contain the error code");
        assert!(
            !result.contains("Unknown error code"),
            "should find the code"
        );
    }

    #[test]
    fn tool_explain_unknown_code() {
        let server = AssuraMcpServer::new();
        let params = ExplainParams {
            code: "A00000".into(),
        };
        let result = server.assura_explain(Parameters(params));
        assert!(
            result.contains("Unknown error code"),
            "should report unknown"
        );
    }

    #[test]
    fn tool_explain_unknown_code_suggests_close_match() {
        let server = AssuraMcpServer::new();
        let params = ExplainParams {
            code: "A0300".into(),
        };
        let result = server.assura_explain(Parameters(params));
        assert!(
            result.contains("Unknown error code"),
            "should report unknown: {result}"
        );
        assert!(
            result.to_ascii_lowercase().contains("did you mean"),
            "should suggest a close match: {result}"
        );
        assert!(
            result.contains("A03001")
                || result.contains("A03002")
                || result.contains("A03005")
                || result.contains("A03006"),
            "suggestion should be a nearby A03xxx code: {result}"
        );
    }

    #[test]
    fn tool_type_map() {
        let server = AssuraMcpServer::new();
        let params = TypeMapParams {
            rust_type: "i64".into(),
        };
        let result = server.assura_type_map(Parameters(params));
        assert!(result.contains("\"rust_type\":\"i64\""));
        assert!(result.contains("Int"), "i64 should map to Int");
    }

    #[test]
    fn tool_infer_inline() {
        let server = AssuraMcpServer::new();
        let params = InferParams {
            source: Some("pub fn double(x: i64) -> i64 { x * 2 }".into()),
            file: None,
        };
        let result = server.assura_infer(Parameters(params));
        let v: serde_json::Value =
            serde_json::from_str(&result).unwrap_or_else(|e| panic!("JSON: {e}\n{result}"));
        assert_eq!(v["vacuous"], false, "{v}");
        assert_eq!(v["success"], true, "{v}");
        let text = v["text"].as_str().unwrap_or(&result);
        assert!(
            text.contains("contract double"),
            "should infer contract for double: {result}"
        );
    }

    #[test]
    fn tool_infer_empty_reports_vacuous() {
        let server = AssuraMcpServer::new();
        let params = InferParams {
            source: Some(String::new()),
            file: None,
        };
        let result = server.assura_infer(Parameters(params));
        let v: serde_json::Value =
            serde_json::from_str(&result).unwrap_or_else(|e| panic!("JSON: {e}\n{result}"));
        assert_eq!(
            v["success"], true,
            "vacuous infer is empty work, not a failure: {v}"
        );
        assert_eq!(v["vacuous"], true, "empty infer must report vacuous: {v}");
        assert_eq!(v["vacuous_reason"], "no functions to infer", "{v}");
    }

    fn assert_path_not_allowed_json(result: &str, probe: &str) {
        let v: serde_json::Value = serde_json::from_str(result).unwrap_or_else(|e| {
            panic!("jail reject must be JSON, not a bare string: {e}\n{result}")
        });
        assert_eq!(v["success"], false, "{v}");
        assert_eq!(v["error"], "path not allowed", "{v}");
        assert_eq!(v["error_kind"], "PATH_NOT_ALLOWED", "{v}");
        assert_eq!(v["message"], PATH_NOT_ALLOWED_MESSAGE, "{v}");
        assert!(
            !result.contains(probe),
            "jail error must not leak the filesystem path: {result}"
        );
    }

    fn assert_tool_path_kind(result: &str, kind: &str, error: &str) {
        let v: serde_json::Value = serde_json::from_str(result)
            .unwrap_or_else(|e| panic!("path/source error must be JSON: {e}\n{result}"));
        assert_eq!(v["success"], false, "{v}");
        assert_eq!(v["error_kind"], kind, "{v}");
        assert_eq!(v["error"], error, "{v}");
    }

    #[test]
    fn tool_path_error_json_oversize_kind() {
        let result = tool_path_error_json(SOURCE_TOO_LARGE.to_string());
        assert_tool_path_kind(&result, "SOURCE_TOO_LARGE", SOURCE_TOO_LARGE);
        assert!(
            !result.contains('\\') && !result.contains('/'),
            "oversize error must not include a path: {result}"
        );
    }

    #[test]
    fn tool_path_error_json_utf8_kind() {
        let result = tool_path_error_json(SOURCE_NOT_UTF8.to_string());
        assert_tool_path_kind(&result, "SOURCE_NOT_UTF8", SOURCE_NOT_UTF8);
        assert!(
            !result.contains('\\') && !result.contains('/'),
            "utf8 error must not include a path: {result}"
        );
    }

    #[test]
    fn tool_path_error_json_resolve_failed_kind() {
        let result = tool_path_error_json("disk full".into());
        assert_tool_path_kind(&result, "RESOLVE_FAILED", "disk full");
    }

    #[test]
    fn tool_check_invalid_utf8_kind() {
        let name = format!("assura_mcp_tool_badutf8_{}.assura", std::process::id());
        std::fs::write(&name, [0xff, 0xfe, 0xfd]).expect("write probe");
        let server = AssuraMcpServer::new();
        let result = server.assura_check(Parameters(CheckParams {
            source: None,
            file: Some(name.clone()),
        }));
        let _ = std::fs::remove_file(&name);
        assert_tool_path_kind(&result, "SOURCE_NOT_UTF8", SOURCE_NOT_UTF8);
        assert!(
            !result.contains(&name),
            "utf8 error must not leak the filesystem path: {result}"
        );
    }

    #[test]
    fn tool_check_missing_source_kind() {
        let server = AssuraMcpServer::new();
        let result = server.assura_check(Parameters(CheckParams {
            source: None,
            file: None,
        }));
        let v: serde_json::Value = serde_json::from_str(&result)
            .unwrap_or_else(|e| panic!("missing source must be JSON: {e}\n{result}"));
        assert_eq!(v["success"], false, "{v}");
        assert_eq!(v["error_kind"], "MISSING_SOURCE", "{v}");
        assert!(
            v["error"]
                .as_str()
                .unwrap_or("")
                .starts_with("Provide either"),
            "{v}"
        );
    }

    #[test]
    fn tool_check_jail_reject_is_json() {
        let server = AssuraMcpServer::new();
        let probe = std::env::temp_dir()
            .join("assura_mcp_jail_check.assura")
            .to_string_lossy()
            .into_owned();
        let params = CheckParams {
            source: None,
            file: Some(probe.clone()),
        };
        let result = server.assura_check(Parameters(params));
        assert_path_not_allowed_json(&result, &probe);
    }

    #[test]
    fn tool_infer_jail_reject_is_json() {
        let server = AssuraMcpServer::new();
        let probe = std::env::temp_dir()
            .join("assura_mcp_jail_infer.rs")
            .to_string_lossy()
            .into_owned();
        let params = InferParams {
            source: None,
            file: Some(probe.clone()),
        };
        let result = server.assura_infer(Parameters(params));
        assert_path_not_allowed_json(&result, &probe);
    }

    #[test]
    fn tool_ir_prompt_jail_reject_is_json() {
        let server = AssuraMcpServer::new();
        let probe = std::env::temp_dir()
            .join("assura_mcp_jail_ir_prompt.assura")
            .to_string_lossy()
            .into_owned();
        let params = IrPromptParams {
            source: None,
            file: Some(probe.clone()),
            decl: None,
            pattern: "auto".into(),
        };
        let result = server.assura_ir_prompt(Parameters(params));
        assert_path_not_allowed_json(&result, &probe);
    }

    #[test]
    fn tool_ir_prompt_unknown_pattern_is_json() {
        let server = AssuraMcpServer::new();
        let params = IrPromptParams {
            source: Some(
                "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n"
                    .into(),
            ),
            file: None,
            decl: None,
            pattern: "not-a-pattern".into(),
        };
        let result = server.assura_ir_prompt(Parameters(params));
        let v: serde_json::Value = serde_json::from_str(&result).unwrap_or_else(|e| {
            panic!("non-path prompt error must be JSON, not a bare string: {e}\n{result}")
        });
        assert_eq!(v["success"], false, "{v}");
        assert_eq!(v["error_kind"], "PROMPT_FAILED", "{v}");
        let err = v["error"].as_str().unwrap_or("");
        assert!(
            err.contains("unknown pattern"),
            "expected unknown-pattern error, got {v}"
        );
    }

    #[test]
    fn tool_ir_prompt_missing_decl_is_json() {
        let server = AssuraMcpServer::new();
        let params = IrPromptParams {
            source: Some(
                "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n"
                    .into(),
            ),
            file: None,
            decl: Some("Missing".into()),
            pattern: "auto".into(),
        };
        let result = server.assura_ir_prompt(Parameters(params));
        let v: serde_json::Value = serde_json::from_str(&result).unwrap_or_else(|e| {
            panic!("non-path prompt error must be JSON, not a bare string: {e}\n{result}")
        });
        assert_eq!(v["success"], false, "{v}");
        assert_eq!(v["error_kind"], "PROMPT_FAILED", "{v}");
        let err = v["error"].as_str().unwrap_or("");
        assert!(
            err.contains("no verification job named"),
            "expected missing-decl error, got {v}"
        );
    }

    #[test]
    fn tool_ir_verify_jail_reject_is_json() {
        let server = AssuraMcpServer::new();
        let probe = std::env::temp_dir()
            .join("assura_mcp_jail_ir_verify.assura")
            .to_string_lossy()
            .into_owned();
        let params = IrVerifyParams {
            source: None,
            file: Some(probe.clone()),
            ir: Some("module X { }".into()),
            ir_file: None,
            decl: None,
        };
        let result = server.assura_ir_verify(Parameters(params));
        assert_path_not_allowed_json(&result, &probe);
    }

    // -----------------------------------------------------------------------
    // assura_ir_verify tests (AI verification loop)
    // -----------------------------------------------------------------------

    #[test]
    fn tool_ir_verify_identity_verified() {
        let server = AssuraMcpServer::new();
        let params = IrVerifyParams {
            source: Some(
                "contract Echo {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n"
                    .into(),
            ),
            file: None,
            ir: Some(
                "module Echo {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n"
                    .into(),
            ),
            ir_file: None,
            decl: None,
        };
        let result = server.assura_ir_verify(Parameters(params));
        let v: serde_json::Value = serde_json::from_str(&result)
            .unwrap_or_else(|e| panic!("identity IR must be JSON: {e}\n{result}"));
        assert_eq!(v["status"], "verified", "{v}");
        let verified = v["summary"]["verified"].as_u64().unwrap_or(0);
        assert!(
            verified >= 1,
            "summary.verified must be >= 1, got {verified}: {v}"
        );
        let clauses = v["clauses"].as_array().expect("clauses array");
        assert!(
            clauses.iter().any(|c| {
                c["status"] == "verified"
                    && c["name"].as_str().is_some_and(|n| n.starts_with("Echo::"))
            }),
            "expected a verified Echo:: clause: {v}"
        );
    }

    #[test]
    fn tool_ir_verify_loose_ensures_names_surviving_edit() {
        let server = AssuraMcpServer::new();
        let params = IrVerifyParams {
            source: Some(
                "contract Double {\n  input(x: Int)\n  output(result: Int)\n  requires { x >= 0 }\n  ensures { result >= 0 }\n}\n"
                    .into(),
            ),
            file: None,
            ir: Some(
                "module double {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $1 = load $0 : Int\n    $2 = arith add $0 $1 : Int\n    $result = load $2 : Int\n  }\n}\n"
                    .into(),
            ),
            ir_file: None,
            decl: None,
        };
        let result = server.assura_ir_verify(Parameters(params));
        let v: serde_json::Value = serde_json::from_str(&result)
            .unwrap_or_else(|e| panic!("loose IR must be JSON: {e}\n{result}"));
        if let Some(success) = v.get("success") {
            assert_eq!(success, true, "{v}");
        }
        let clauses = v["clauses"].as_array().expect("clauses array");
        let ensures = clauses
            .iter()
            .find(|c| c["name"].as_str().is_some_and(|n| n.ends_with("::ensures")))
            .unwrap_or_else(|| panic!("expected an ensures clause: {v}"));
        assert_eq!(ensures["status"], "verified", "{v}");
        let weak = ensures["weak_spec"]
            .as_array()
            .unwrap_or_else(|| panic!("expected weak_spec on the ensures clause: {v}"));
        assert!(
            weak.iter().any(|d| d == "+ -> -"),
            "weak_spec must name the surviving edit, got {v}"
        );
    }

    #[test]
    fn tool_ir_verify_decl_selects_second_contract() {
        let server = AssuraMcpServer::new();
        let source = "\
contract First {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x }\n}\n\
contract Inc {\n  input(x: Int)\n  output(result: Int)\n  ensures { result == x + 1 }\n}\n";
        let ir = "module First {\n  fn #0 : ($0: Int) -> Int ! pure\n  {\n    $result = load $0 : Int\n  }\n}\n";
        let without = server.assura_ir_verify(Parameters(IrVerifyParams {
            source: Some(source.into()),
            file: None,
            ir: Some(ir.into()),
            ir_file: None,
            decl: None,
        }));
        let v_without: serde_json::Value =
            serde_json::from_str(&without).unwrap_or_else(|e| panic!("JSON: {e}\n{without}"));
        assert_eq!(v_without["status"], "verified", "{v_without}");
        let clauses_without = v_without["clauses"].as_array().expect("clauses");
        assert!(
            clauses_without
                .iter()
                .any(|c| c["name"].as_str().is_some_and(|n| n.starts_with("First::"))),
            "identity IR matches First when decl is omitted: {v_without}"
        );
        let with = server.assura_ir_verify(Parameters(IrVerifyParams {
            source: Some(source.into()),
            file: None,
            ir: Some(ir.into()),
            ir_file: None,
            decl: Some("Inc".into()),
        }));
        let v_with: serde_json::Value =
            serde_json::from_str(&with).unwrap_or_else(|e| panic!("JSON: {e}\n{with}"));
        assert_ne!(
            v_with["status"], "verified",
            "decl=Inc must not verify identity IR: {v_with}"
        );
        let empty = vec![];
        let clauses_with = v_with["clauses"].as_array().unwrap_or(&empty);
        assert!(
            clauses_with
                .iter()
                .all(|c| !c["name"].as_str().is_some_and(|n| n.starts_with("First::"))),
            "decl=Inc must not report First clauses: {v_with}"
        );
    }

    #[test]
    fn tool_ir_verify_bad_ir() {
        let server = AssuraMcpServer::new();
        let params = IrVerifyParams {
            source: Some("contract Echo {\n  input(x: Int)\n  output(result: Int)\n}\n".into()),
            file: None,
            ir: Some("not valid IR".into()),
            ir_file: None,
            decl: None,
        };
        let result = server.assura_ir_verify(Parameters(params));
        assert!(
            result.contains("error"),
            "bad IR should produce error: {result}"
        );
    }

    #[test]
    fn tool_ir_verify_missing_params() {
        let server = AssuraMcpServer::new();
        let params = IrVerifyParams {
            source: None,
            file: None,
            ir: Some("module X { }".into()),
            ir_file: None,
            decl: None,
        };
        let result = server.assura_ir_verify(Parameters(params));
        let v: serde_json::Value = serde_json::from_str(&result)
            .unwrap_or_else(|e| panic!("missing contract must be JSON: {e}\n{result}"));
        assert_eq!(v["success"], false, "{v}");
        assert_eq!(v["error_kind"], "MISSING_SOURCE", "{v}");
        assert!(
            v["error"]
                .as_str()
                .unwrap_or("")
                .starts_with("Provide either"),
            "{v}"
        );
    }

    #[test]
    fn tool_ir_verify_missing_ir() {
        let server = AssuraMcpServer::new();
        let params = IrVerifyParams {
            source: Some("contract C { requires { true } }".into()),
            file: None,
            ir: None,
            ir_file: None,
            decl: None,
        };
        let result = server.assura_ir_verify(Parameters(params));
        let v: serde_json::Value = serde_json::from_str(&result)
            .unwrap_or_else(|e| panic!("missing IR must be JSON: {e}\n{result}"));
        assert_eq!(v["success"], false, "{v}");
        assert_eq!(v["error_kind"], "MISSING_SOURCE", "{v}");
        let err = v["error"].as_str().unwrap_or("");
        assert!(err.contains("`ir`"), "error must name `ir`: {v}");
        assert!(err.contains("`ir_file`"), "error must name `ir_file`: {v}");
        assert!(
            !err.contains("`source`"),
            "error must not name `source` when IR is missing: {v}"
        );
        assert!(
            !err.contains("`file`"),
            "error must not name `file` when IR is missing: {v}"
        );
    }
}
