use clap::{Args, CommandFactory, Subcommand};
use clap_complete::Shell;
use std::process;

use assura_config::{OutputMode, Verbosity};

use super::*;

// ---------------------------------------------------------------------------
// CLI argument definitions (clap 4)
// ---------------------------------------------------------------------------

#[derive(clap::Parser)]
#[command(name = "assura", version, about = "The Assura contract compiler")]
#[command(subcommand_required = true)]
struct Cli {
    #[command(flatten)]
    global: GlobalOpts,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Args, Clone)]
struct GlobalOpts {
    /// Output diagnostics as JSON
    #[arg(long, global = true)]
    json: bool,

    /// Output diagnostics as rich terminal (default)
    #[arg(long, global = true)]
    human: bool,

    /// Show timing, intermediate results, Z3 stats
    #[arg(short, long, global = true)]
    verbose: bool,

    /// Suppress all output except errors
    #[arg(short, long, global = true)]
    quiet: bool,
}

impl GlobalOpts {
    fn output_mode(&self) -> OutputMode {
        if self.json {
            OutputMode::Json
        } else {
            OutputMode::Human
        }
    }

    fn verbosity(&self) -> Verbosity {
        if self.verbose {
            Verbosity::Verbose
        } else if self.quiet {
            Verbosity::Quiet
        } else {
            Verbosity::Normal
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Full pipeline: parse, resolve, type-check, verify
    Check {
        /// Source file to check (use `-` to read from stdin)
        file: String,

        /// Verification layer (0=structural, 1=SMT, 2=quantified/termination, 3=BMC)
        #[arg(long)]
        layer: Option<u8>,

        /// SMT solver backend
        #[arg(long, value_parser = parse_solver)]
        solver: Option<assura_smt::SolverChoice>,

        /// Watch for file changes and re-check
        #[arg(short, long)]
        watch: bool,

        /// Print verification statistics (clause counts, solve times)
        #[arg(long)]
        stats: bool,

        /// Write SMT-LIB2 files for each verification query to this directory
        #[arg(long, value_name = "DIR")]
        dump_smt: Option<String>,

        /// Display unsat cores for verified clauses
        #[arg(long)]
        show_cores: bool,

        /// Treat SMT Unknown (including known limitations) and Timeout as errors
        #[arg(long)]
        strict: bool,

        /// When FILE is a directory, only check demos marked SHOWCASE (must-pass)
        #[arg(long)]
        showcase_only: bool,

        /// SMT solver timeout in milliseconds (overrides assura.toml [verify] timeout).
        /// Requests below 10000 are raised to 10000.
        #[arg(long, value_name = "MS")]
        timeout: Option<u64>,
    },

    /// Verify inline contract annotations in Rust source files
    ///
    /// Proves `/// @requires` / `@ensures` against a co-located `.ir` sidecar or an
    /// encoded Rust body. Encoded surface includes arith, if/match, wrapping/bitops,
    /// checked_*/overflowing_* peels, is_power_of_two, ilog*, abs/min/max/clamp, …
    /// Full list: CONTRIBUTING.md "check-rust body proof". Ensures without a body
    /// model exit non-zero as `body_not_modeled` (not a soft pass).
    CheckRust {
        /// Rust source file or directory to check
        path: String,

        /// Verification layer (0=structural, 1=SMT, 2=quantified/termination, 3=BMC)
        #[arg(long, default_value_t = 1)]
        layer: u8,

        /// SMT solver backend
        #[arg(long, value_parser = parse_solver)]
        solver: Option<assura_smt::SolverChoice>,

        /// Enable LLM-assisted body-vs-contract analysis
        #[arg(long)]
        llm: bool,

        /// Suggest contracts for unannotated functions (combine with --llm for richer analysis)
        #[arg(long)]
        suggest: bool,

        /// LLM provider (anthropic, openai, ollama)
        #[arg(long, default_value = "anthropic", value_parser = parse_llm_provider)]
        llm_provider: String,

        /// LLM model name
        #[arg(long)]
        llm_model: Option<String>,

        /// Only suggest for public functions (with --suggest)
        #[arg(long)]
        public_only: bool,

        /// Only suggest for unsafe functions (with --suggest)
        #[arg(long)]
        unsafe_only: bool,

        /// Enable Level 2 LLM lemma verification (combine with --llm for richer analysis)
        #[arg(long)]
        llm_verify: bool,
    },

    /// Suggest contracts from cargo-fuzz crash artifacts
    SuggestFromCrash {
        /// Crash artifact file
        #[arg(long, conflicts_with = "crash_dir")]
        crash_input: Option<String>,

        /// Directory of crash artifacts (processes all crash-*/oom-*/timeout-* files)
        #[arg(long, conflicts_with = "crash_input")]
        crash_dir: Option<String>,

        /// Rust source file or directory containing the crashing function
        #[arg(long)]
        target: String,

        /// Stack trace file (from RUST_BACKTRACE=1 output)
        #[arg(long)]
        stacktrace: Option<String>,

        /// LLM provider (anthropic, openai, ollama)
        #[arg(long, default_value = "anthropic", value_parser = parse_llm_provider)]
        llm_provider: String,

        /// LLM model name
        #[arg(long)]
        llm_model: Option<String>,
    },

    /// Generate Rust code from a contract file
    Build {
        /// Source file to build
        file: String,

        /// Output directory for generated code
        #[arg(long, default_value = "generated")]
        output: String,

        /// Compilation target
        #[arg(long, value_parser = parse_target)]
        target: Option<assura_codegen::CompileTarget>,

        /// Skip cargo check on generated code
        #[arg(long)]
        no_check: bool,

        /// SMT solver backend
        #[arg(long, value_parser = parse_solver)]
        solver: Option<assura_smt::SolverChoice>,

        /// Generate runtime contract checks that persist in release builds
        #[arg(long)]
        runtime_checks: bool,

        /// Fill missing contract bodies: offline ensures heuristics first, then LLM for residuals
        #[arg(long)]
        auto_implement: bool,

        /// Write analyzable heuristic IR next to the source (no LLM); co-located for check/build
        #[arg(long)]
        write_ir: bool,

        /// Emit a binary crate with `fn main` that exercises the primary contract
        #[arg(long)]
        bin: bool,
    },

    /// Create a new Assura project
    Init {
        /// Project name
        name: String,
    },

    /// Explain an error code (e.g., A03001)
    Explain {
        /// Error code to explain
        code: String,
    },

    /// Format an .assura source file
    Fmt {
        /// Source file or directory to format (use `-` to read from stdin, write to stdout)
        file: String,

        /// Check formatting without modifying the file
        #[arg(long)]
        check: bool,
    },

    /// Generate skeleton Assura contracts from a Rust source file
    Infer {
        /// Rust source file (.rs) to analyze
        file: String,

        /// Generate contract for a specific function only
        #[arg(long)]
        function: Option<String>,

        /// Write output to a file instead of stdout
        #[arg(short, long)]
        output: Option<String>,

        /// Show suggestions without modifying any files
        #[arg(long)]
        dry_run: bool,

        /// Focus on specific risk patterns (comma-separated: unwrap,panic,division,index,unsafe)
        #[arg(long)]
        focus: Option<String>,
    },

    /// Generate proptest/boundary/smoke tests from contracts
    TestGen {
        /// Source file to generate tests from
        file: String,

        /// Output file for generated tests (default: stdout)
        #[arg(short, long)]
        output: Option<String>,
    },

    /// Print a compact reference for AI coding agents
    AgentInstructions,

    /// Check installation: Z3, CVC5, Rust toolchain, WASM target
    Doctor,

    /// Start the Language Server Protocol server
    Lsp,

    /// Generate shell completion scripts
    ///
    /// Human mode writes the shell script to stdout (for `source <(…)`).
    /// With global `--json`, emits `{"command","shell","script"}` instead
    /// so agents that pass `--json` everywhere get parseable output.
    Completions {
        /// Shell to generate completions for
        shell: Shell,
    },

    /// Show contract coverage of a Rust project
    Coverage {
        /// Path to Cargo workspace root (default: current directory)
        #[arg(default_value = ".")]
        path: String,

        /// Directory containing .assura contract files
        #[arg(long, default_value = "contracts")]
        contracts_dir: String,

        /// Output format: human (colored terminal) or json
        #[arg(long, default_value = "human")]
        format: String,

        /// Exit 1 if coverage is below this percentage (for CI)
        #[arg(long)]
        min_coverage: Option<f64>,
    },

    /// Scan a Rust project and verify inferred contracts
    Audit {
        /// Path to Cargo workspace root (default: current directory)
        #[arg(default_value = ".")]
        path: String,

        /// Contract depth: shallow (types only), medium (+ heuristics), deep
        #[arg(long, default_value = "medium", value_parser = parse_audit_depth)]
        depth: String,

        /// Output format: human (colored terminal) or json
        #[arg(long, default_value = "human")]
        format: String,

        /// Only audit functions matching pattern (e.g. "parser::*")
        #[arg(long)]
        focus: Option<String>,

        /// Maximum functions to audit
        #[arg(long)]
        max_functions: Option<usize>,

        /// Per-function Z3 timeout in milliseconds
        #[arg(long, default_value_t = 5000)]
        timeout: u64,

        /// Only audit unsafe functions
        #[arg(long)]
        unsafe_only: bool,
    },

    /// Interactive contract playground
    Repl,

    /// Structural diff between two contract files.
    ///
    /// Exit 0 means the contracts match. Exit 1 means they differ.
    /// Exit 2 means a file could not be read.
    Diff {
        /// Original contract file
        old: String,
        /// Updated contract file
        new: String,
        /// Output format: human or json
        #[arg(long, default_value = "human")]
        format: String,
        /// Run SMT verification of contract evolution (precondition
        /// weakening + postcondition strengthening)
        #[arg(long)]
        verify: bool,
    },

    /// Emit an AI prompt to generate Implementation IR for a contract
    IrPrompt {
        /// Assura source file
        file: String,

        /// Declaration name (required when the file has multiple verification jobs)
        #[arg(long)]
        decl: Option<String>,

        /// List declaration names eligible for IR prompts (one per line)
        #[arg(long)]
        list: bool,

        /// Pattern overlay: auto, identity, arithmetic, length-copy, call-chain, bounds-check, field-access
        #[arg(long, default_value = "auto")]
        pattern: String,
    },

    /// Parse, validate, and codegen an Implementation IR file (Section 4)
    Ir {
        /// IR text file to process
        file: String,

        /// Contract file to validate against
        #[arg(long)]
        contract: Option<String>,

        /// Output directory for generated Rust (default: stdout)
        #[arg(short, long)]
        output: Option<String>,

        /// Run SMT verification of IR against the contract (requires --contract)
        #[arg(long)]
        verify: bool,

        /// Run SMT verification only, skip codegen (requires --contract)
        #[arg(long)]
        verify_only: bool,
    },

    /// Generate documentation from contract files
    Doc {
        /// Source file or directory to document
        file: String,

        /// Output directory (default: stdout)
        #[arg(short, long)]
        output: Option<String>,

        /// Include verification results in documentation
        #[arg(long)]
        verify: bool,
    },

    /// Start the MCP (Model Context Protocol) server for AI agent integration
    Mcp,
}

fn parse_solver(s: &str) -> Result<assura_smt::SolverChoice, String> {
    assura_smt::SolverChoice::from_str_loose(s)
        .ok_or_else(|| format!("invalid solver: {s} (expected z3, cvc5, or portfolio)"))
}

fn parse_closed_set(value: &str, candidates: &[&str], what: &str) -> Result<String, String> {
    if candidates.iter().any(|c| c.eq_ignore_ascii_case(value)) {
        return Ok(value.to_ascii_lowercase());
    }
    match crate::suggest::did_you_mean(value, candidates) {
        Some(hint) => Err(format!("unknown {what} '{value}' (did you mean {hint}?)")),
        None => Err(format!(
            "unknown {what} '{value}' (expected {})",
            candidates.join(", ")
        )),
    }
}

fn parse_llm_provider(s: &str) -> Result<String, String> {
    parse_closed_set(s, crate::suggest::LLM_PROVIDERS, "LLM provider")
}

/// Audit contract depths accepted by `--depth`.
const AUDIT_DEPTHS: &[&str] = &["shallow", "medium", "deep"];

fn parse_audit_depth(s: &str) -> Result<String, String> {
    parse_closed_set(s, AUDIT_DEPTHS, "audit depth")
}

/// Prefer global `--json` when a command's own `--format` is still the
/// default `"human"`. Explicit `--format json|human` always wins.
fn resolve_format_with_global_json(output_mode: OutputMode, format: String) -> String {
    if output_mode == OutputMode::Json && format == "human" {
        "json".to_string()
    } else {
        format
    }
}

fn parse_target(s: &str) -> Result<assura_codegen::CompileTarget, String> {
    assura_codegen::CompileTarget::from_str_loose(s)
        .ok_or_else(|| format!("invalid target: {s} (expected native or wasm)"))
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

pub fn run() {
    // #977: when agents pass global --json, clap's missing-arg / invalid-value
    // errors must not dump human text to stderr with empty stdout.
    let cli = match <Cli as clap::Parser>::try_parse() {
        Ok(c) => c,
        Err(e) => {
            use clap::error::ErrorKind;
            // Help/version still use clap's normal stdout path.
            if matches!(
                e.kind(),
                ErrorKind::DisplayHelp
                    | ErrorKind::DisplayVersion
                    | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            ) {
                e.exit();
            }
            let wants_json = std::env::args_os().any(|a| a == "--json");
            if wants_json {
                let report = serde_json::json!({
                    "ok": false,
                    "error": "cli_error",
                    "kind": format!("{:?}", e.kind()),
                    "message": e.to_string().trim().to_string(),
                });
                println!("{}", serde_json::to_string_pretty(&report).unwrap());
                process::exit(e.exit_code());
            }
            e.exit();
        }
    };
    let output_mode = cli.global.output_mode();
    let verbosity = cli.global.verbosity();

    match cli.command {
        Commands::Check {
            file,
            layer,
            solver,
            watch,
            stats,
            dump_smt,
            show_cores,
            strict,
            showcase_only,
            timeout,
        } => run_check(CheckOptions {
            filename: &file,
            output_mode,
            verbosity,
            layer,
            solver,
            watch,
            stats,
            dump_smt: dump_smt.as_deref(),
            show_cores,
            strict,
            showcase_only,
            timeout,
        }),
        Commands::CheckRust {
            path,
            layer,
            solver,
            llm,
            suggest,
            llm_provider,
            llm_model,
            public_only,
            unsafe_only,
            llm_verify,
        } => run_check_rust(
            &path,
            output_mode,
            verbosity,
            layer,
            solver,
            LlmOpts {
                llm,
                suggest,
                provider: &llm_provider,
                model: llm_model.as_deref(),
                public_only,
                unsafe_only,
                llm_verify,
            },
        ),
        Commands::SuggestFromCrash {
            crash_input,
            crash_dir,
            target,
            stacktrace,
            llm_provider,
            llm_model,
        } => run_suggest_from_crash(SuggestFromCrashOpts {
            crash_input: crash_input.as_deref(),
            crash_dir: crash_dir.as_deref(),
            target: &target,
            stacktrace_file: stacktrace.as_deref(),
            llm_provider: &llm_provider,
            llm_model: llm_model.as_deref(),
            output_mode,
            verbosity,
        }),
        Commands::Build {
            file,
            output,
            target,
            no_check,
            solver,
            runtime_checks,
            auto_implement,
            write_ir,
            bin,
        } => run_build(BuildOpts {
            filename: &file,
            output_mode,
            verbosity,
            cli_output: &output,
            cli_target: target,
            no_check,
            cli_solver: solver,
            runtime_checks,
            auto_implement,
            write_ir,
            bin,
        }),
        Commands::Init { name } => run_init(&name, output_mode),
        Commands::Explain { code } => run_explain(&code, output_mode),
        Commands::Fmt { file, check } => run_fmt(&file, check, output_mode),
        Commands::Infer {
            file,
            function,
            output,
            dry_run,
            focus,
        } => run_infer(
            &file,
            function.as_deref(),
            output.as_deref(),
            dry_run,
            focus.as_deref(),
            output_mode,
        ),
        Commands::TestGen { file, output } => {
            run_test_gen(&file, output.as_deref(), verbosity, output_mode)
        }
        Commands::AgentInstructions => run_agent_instructions(output_mode),
        Commands::Doctor => run_doctor(output_mode, verbosity),
        Commands::Lsp => run_lsp(),
        Commands::Completions { shell } => {
            // Human mode: raw shell script on stdout (for `source <(assura completions bash)`).
            // --json: wrap the script so agents that pass --json everywhere get parseable output.
            if output_mode == OutputMode::Json {
                let mut script = Vec::new();
                clap_complete::generate(shell, &mut Cli::command(), "assura", &mut script);
                let script = String::from_utf8_lossy(&script).into_owned();
                let shell_name = match shell {
                    Shell::Bash => "bash",
                    Shell::Zsh => "zsh",
                    Shell::Fish => "fish",
                    Shell::PowerShell => "powershell",
                    Shell::Elvish => "elvish",
                    _ => "unknown",
                };
                let report = serde_json::json!({
                    "command": "completions",
                    "shell": shell_name,
                    "script": script,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".into())
                );
            } else {
                clap_complete::generate(
                    shell,
                    &mut Cli::command(),
                    "assura",
                    &mut std::io::stdout(),
                );
            }
        }
        Commands::Coverage {
            path,
            contracts_dir,
            format,
            min_coverage,
        } => {
            // Keep global --json for invalid --format so agents get JSON errors
            // even when --format xml wins over the default human resolve path.
            let as_json = output_mode == OutputMode::Json || format == "json";
            let format = resolve_format_with_global_json(output_mode, format);
            run_coverage(&path, &contracts_dir, &format, min_coverage, as_json);
        }
        Commands::Audit {
            path,
            depth,
            format,
            focus,
            max_functions,
            timeout,
            unsafe_only,
        } => {
            let as_json = output_mode == OutputMode::Json || format == "json";
            let format = resolve_format_with_global_json(output_mode, format);
            run_audit(AuditOptions {
                path: &path,
                depth: &depth,
                format: &format,
                focus: focus.as_deref(),
                max_functions,
                timeout_ms: timeout,
                unsafe_only,
                as_json,
            });
        }
        Commands::Repl => run_repl(output_mode),
        Commands::Diff {
            old,
            new,
            format,
            verify,
        } => {
            let as_json = output_mode == OutputMode::Json || format == "json";
            let format = resolve_format_with_global_json(output_mode, format);
            let (has_diff, structural_json) = run_diff(&old, &new, &format, as_json);
            if verify {
                // JSON: single document (structural + evolution). Do not print
                // structural JSON alone first (that produced two JSON objects).
                if format == "json" {
                    run_diff_verify(&old, &new, &format, Some(structural_json), as_json);
                } else {
                    run_diff_verify(&old, &new, &format, None, as_json);
                }
                // When --verify is used, exit code depends on evolution
                // verification (run_diff_verify exits non-zero on failure).
            } else {
                if format == "json" {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&structural_json).unwrap()
                    );
                }
                if has_diff {
                    process::exit(1);
                }
            }
        }
        Commands::IrPrompt {
            file,
            decl,
            list,
            pattern,
        } => ir_prompt_cmd::run_ir_prompt(
            &file,
            decl.as_deref(),
            list,
            &pattern,
            verbosity,
            output_mode,
        ),
        Commands::Ir {
            file,
            contract,
            output,
            verify,
            verify_only,
        } => run_ir(
            &file,
            contract.as_deref(),
            output.as_deref(),
            verbosity,
            output_mode,
            verify || verify_only,
            verify_only,
        ),
        Commands::Doc {
            file,
            output,
            verify,
        } => run_doc(&file, output.as_deref(), verify, output_mode, verbosity),
        Commands::Mcp => {
            let rt = match tokio::runtime::Runtime::new() {
                Ok(rt) => rt,
                Err(e) => {
                    if output_mode == OutputMode::Json {
                        let report = serde_json::json!({
                            "ok": false,
                            "error": "runtime_init_failed",
                            "message": format!("failed to create tokio runtime: {e}"),
                        });
                        println!("{}", serde_json::to_string_pretty(&report).unwrap());
                    } else {
                        eprintln!("Error: failed to create tokio runtime: {e}");
                    }
                    std::process::exit(1);
                }
            };
            rt.block_on(async {
                if let Err(e) = assura_mcp::run_mcp_server().await {
                    if output_mode == OutputMode::Json {
                        let report = serde_json::json!({
                            "ok": false,
                            "error": "mcp_server_error",
                            "message": format!("{e}"),
                        });
                        println!("{}", serde_json::to_string_pretty(&report).unwrap());
                    } else {
                        eprintln!("MCP server error: {e}");
                    }
                    std::process::exit(1);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::Cli;

    #[test]
    fn check_timeout_help_mentions_the_ten_second_floor() {
        let mut cmd = Cli::command();
        let check = cmd.find_subcommand_mut("check").expect("check subcommand");
        let help = check.render_long_help().to_string();
        assert!(
            help.contains("raised to 10000"),
            "check --timeout help must say short values are raised to 10000 ms:\n{help}"
        );
    }
}
