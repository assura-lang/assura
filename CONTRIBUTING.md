# Contributing to Assura

Thank you for your interest in Assura! This guide covers everything you
need to set up, build, test, and submit changes.

## Prerequisites

- **Rust 1.91+** (edition 2024). Workspace `rust-version` is `1.91.0`;
  `cargo build` on an older rustc fails with a clear MSRV error.
  Edition 2024 starts at 1.85. Current dependencies such as rmcp,
  tonic, time, zip, and darling declare rust-version 1.88.

The Z3 SMT solver is downloaded automatically during `cargo build` (via
the `z3` crate's `gh-release` feature), so no manual Z3 installation is
needed.

CVC5 is optional (portfolio solver mode). It is not in Homebrew; use the
setup script instead:

```bash
bash scripts/setup-cvc5.sh
# paste the printed export lines (CVC5_LIB_DIR, CVC5_INCLUDE_DIR)
```

## Getting Started

**Docs site:** [https://assura-lang.github.io/assura/](https://assura-lang.github.io/assura/)
([preferred URLs](docs/URLS.md))

**Where to start (issues):**

- [good first issue](https://github.com/assura-lang/assura/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)
- [help wanted](https://github.com/assura-lang/assura/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22)
- Discussions: [Announcements](https://github.com/assura-lang/assura/discussions/1400), [Q&A](https://github.com/assura-lang/assura/discussions/1402)

**Try the released CLI** (optional, no clone required):

```bash
cargo install assura --locked
assura doctor
assura check demos/libwebp-huffman.assura   # needs a clone or your own .assura file
```

Prebuilt installers: [GitHub Releases](https://github.com/assura-lang/assura/releases).
Co-publish details: [docs/CRATES-IO.md](docs/CRATES-IO.md).

**Develop from a clone:**

```bash
git clone https://github.com/assura-lang/assura.git
cd assura
cargo test --workspace
# Local binary without publishing:
cargo run --bin assura -- check demos/libwebp-huffman.assura
```

If all tests pass, you are ready to contribute.

### Fuzzing (optional, needs nightly)

The weekly **Fuzz** workflow and local fuzzing require a **nightly** toolchain
(sanitizer / coverage flags). Targets live under `fuzz/`:

```bash
rustup toolchain install nightly --component rust-src
cargo install cargo-fuzz --locked
cargo +nightly fuzz run fuzz_lex -- -max_total_time=30
cargo +nightly fuzz run fuzz_parse -- -max_total_time=30
cargo +nightly fuzz run fuzz_typecheck -- -max_total_time=30
```

See `fuzz/README.md` for details. Crash artifacts land under `fuzz/artifacts/`.

### Where to start

Look for issues labeled
[`good first issue`](https://github.com/assura-lang/assura/labels/good%20first%20issue)
for newcomer-friendly tasks. Issues labeled
[`help wanted`](https://github.com/assura-lang/assura/labels/help%20wanted)
are open for contribution.

Good first areas: adding test fixtures in `tests/fixtures/`, improving
error messages in `assura-diagnostics`, and expanding demo contracts in
`demos/`.

**Not part of the default workspace:** `crates/assura-driver` is an
exploratory rustc driver (`publish = false`, listed in root
`Cargo.toml` `exclude`). It needs nightly + `rustc-dev`. Do not expect
`cargo test --workspace` to build it.

## Project Structure

The compiler is a Cargo workspace with one crate per pipeline stage:

```
Source (.assura)
  --> assura-parser     Lexer (logos) + recursive-descent parser (rowan CST)
  --> assura-resolve    Name resolution, symbol table, scope analysis
  --> assura-types      Type checking, 50+ domain-specific checkers
  --> assura-smt        Z3 SMT solver integration, verification
  --> assura-codegen    Rust code generation via prettyplease
  --> assura-cli        CLI binary (check, build, init, fmt, explain, ...)
  --> assura-lsp        Language Server Protocol (tower-lsp)
```

Supporting crates: `assura-diagnostics` (error types), `assura-config`
(project configuration), `assura-fmt` (formatter), `assura-pipeline`
(multi-file compilation orchestration), `assura-macros` (`#[contract]`
and `#[trust]` proc macros), `assura-stdlib` (standard library
definitions), `assura-mcp` (MCP server), `assura-rust-analyzer` (Rust
source analysis), `assura-bench` (benchmarks), `assura-server`
(gRPC/HTTP API).

## Issues and triage

New issues from outside maintainers are labeled `needs-triage`
automatically (see `.github/workflows/issue-triage.yml`). They stay in
that inbox until a maintainer accepts them by adding `ready` and
removing `needs-triage`. Issues opened by repository owners, org
members, or collaborators skip the inbox and receive `ready`
immediately.

| Label | Meaning |
|-------|---------|
| `needs-triage` | New external report; not yet accepted for implementation |
| `ready` | Accepted; automation and contributors may pick it up |
| `needs-info` | Waiting on the reporter for more detail |

Once an issue is accepted (`ready`), reopening it does not put it back
in `needs-triage` automatically. Remove `ready` (or add `needs-info`) if
work should pause.

Please include reproduction steps (or a clear feature request), expected
vs actual behavior, and your Assura version when filing bugs.

**Agent / maintainer automation** follows the canonical owned-repo
policy in `github-interaction` (issue triage + comment scope): only
implement `ready` (or legacy unlabeled) issues; never auto-implement
pure `needs-triage` or `needs-info`; when filing as owner, use
`--label "…,ready"`. External comments on a ready issue do not expand
implementation scope (title/body + creator/maintainer comments only).

**Human outreach issues:** If acceptance criteria include posting to external channels (Show HN, RFMIG Zulip, awesome-list PRs, etc.), do not close the issue when only documentation or draft copy lands. Either keep the issue open until the send/record step is done, or split `docs:` from `outreach:` / human-action issues. See #1410, #1411, and the lesson from PR #1432.

## Development Workflow

### Dependabot

Patch and minor dependency PRs are approved and auto-merged when the
required `ci` check is green on current `main`. After another PR lands,
`.github/workflows/rebase-dependabot.yml` rebases any open bump that is
behind so auto-merge can continue. Do not merge `main` into those
branches by hand. Leave release-please PRs (`autorelease: pending`)
for an explicit human merge.

### 1. Make your change

Edit the relevant crate. Every compiler pass lives in its own crate
under `crates/`.

### 2. Run the pre-commit gate

Full pre-commit gate (matches the rust-path CI jobs: fmt, clippy, tests,
package, no-Z3, and MSRV 1.91.0). Use `--locked` so `Cargo.lock` is not
rewritten accidentally. A PR that only adds or edits `demos/*.assura`
skips those jobs and runs codegen-validation instead (step 3).

```bash
cargo fmt --all -- --check
# Language sources. One-line `requires { ... }` expands. A clause with
# no braces, such as `decreases n`, stays on one line.
cargo run --locked --bin assura -- fmt --check examples
cargo run --locked --bin assura -- fmt --check demos
cargo clippy --workspace --locked -- -D warnings
cargo deny check
bash scripts/guards.sh
bash scripts/check-publish-plan.sh
bash scripts/check-cargo-package.sh   # every publishable crate; see docs/CRATES-IO.md
cargo clippy -p assura-smt --features cvc5-verify --locked -- -D warnings
cargo nextest run --workspace --locked
cargo check -p assura-smt --no-default-features --locked
rustup toolchain install 1.91.0
cargo +1.91.0 check --locked
```

Fast lint also runs these, and a codegen or tooling change runs the bench:

```bash
python3 scripts/test_apply_release_notes.py
python3 scripts/test_workflow_triggers.py
cargo bench -p assura-bench --locked --bench pipeline full_pipeline -- --sample-size 10 --quiet --noplot
```

`cargo test --doc --workspace --locked` is the local rustdoc check CI does
not run, and `cargo test --workspace --locked` is a different harness
(tests share a process).

Faster local gate (fmt + guards + clippy on key crates + one demo check):

```bash
bash scripts/preflight.sh
bash scripts/preflight.sh assura-types assura-smt   # subset
```

While iterating on a single crate (faster, agent-friendly):

```bash
cargo fmt -- <changed files>
cargo clippy -p <crate> --locked -- -D warnings
cargo check -p <crate> --locked
cargo test -p <crate> --locked --lib
```

### `check-rust` body proof

User-facing map (modeled / `body_not_modeled` / soundness refusals):
[`docs/CHECK-RUST-SURFACE.md`](docs/CHECK-RUST-SURFACE.md). Keep this
section as the contributor residual detail when the encoder changes.

`assura check-rust` proves `/// @ensures` against either a co-located
`{Name}.ir` sidecar or a **encoded** Rust body. Encoded surface includes
int/bool arith, if/else/match, multi-let / pure `let mut` (incl. `let y = if/match …; y + n`), if/match-over-binary (both sides),
unary-neg, cast-of-if, method-on-if receivers, single if method-arg via distribute; peel `&`/`*` outer layers; `checked_add`/`checked_sub`/`checked_mul`({0,±1,2})/`checked_div`/`checked_rem`(const)/`checked_neg()`/`checked_abs()`/`checked_ilog2`/`checked_ilog10`/`checked_pow`(0..=4)/`checked_next_power_of_two`(unsigned)/`checked_shl`/`checked_shr`(const n).`unwrap_or` / `.unwrap_or_default` (→ 0); `checked_{add,sub,mul,div,rem,neg,abs,ilog2,ilog10,next_power_of_two,pow,shl,shr}(…).is_some()`/`.is_none()` → overflow-bound bools; `overflowing_{add,sub,mul,div,rem,neg,shl,shr,pow}(…).0` → wrapping_* (pow const exp ≤4; div/rem nonzero); `overflowing_*(…).1` → overflow flag (dual of `checked_*(…).is_none()`, const where required; div/rem refuse 0), abs/min/max/clamp/signum/saturating (incl. u64 via synthetic max)/

abs_diff, &&/||, is_multiple_of, into/as, PartialOrd/borrow/deref/pow/default,
fixed-width wrapping_* (incl. nested width fallback, `wrapping_pow` with
const exp ≤4, `wrapping_abs`, `wrapping_div`/`wrapping_rem` with nonzero const
or positive path-param divisor, and `wrapping_{add,sub}_{signed,unsigned}`),
variable wrapping_shl/shr and rotate through 64 bits, BitAnd/Or/Xor (const mask ≤64; both-var signed/
unsigned ≤64), variable bitwise `!x` ≤64, pot `is_power_of_two` through u64,
variable `ilog2`/`ilog10`/`next_power_of_two` for unsigned path params ≤64
(and signed `ilog2`/`ilog10` ≤64 with `a>0` math log; `a<=0` modeled as 0),
variable `isqrt` for unsigned path params ≤64, `u64`/`usize` `MAX`/`MIN` associated consts, signed/unsigned path-param
`count_ones`/`count_zeros` (≤64; signed via bit-pattern map),
`trailing_zeros`/`leading_zeros`/`trailing_ones`/`leading_ones`/`reverse_bits`/`swap_bytes` (≤64; signed fixed-width via bit-pattern map;
ones via NOT+zeros), and `rem_euclid`/`div_euclid`/`div_ceil`/`next_multiple_of` with a positive
const or `NonZeroU*` path-param divisor (`.get()` peels; `div_ceil` needs a
non-neg receiver). `signum` is nestable in arith (clamp to [-1, 1]). Top-level
`wrapping_neg` expands to multi-block if (MIN stays MIN).

Residual `body_not_modeled` (intentional or hard; do not re-discover as unknown
gaps):

| Shape | Reason |
|-------|--------|
| Panic paths (`/0`, `%0`, `/`/`%` with zero-including path divisors, `is_multiple_of(0)`, literal `0.ilog2()`) | Soundness: do not encode panic as free SMT div/mod |
| `rem_euclid`/`div_euclid`/`div_ceil`/`next_multiple_of` with non-positive or zero-including divisors | Same soundness rule; use a positive const or `NonZeroU*` param |
| `while`/`for`/`loop` without `@loop_invariant` / `#[loop_invariant]` / `#[invariant]`, or a loop body/header that is not only assignments | `body_not_modeled` with reason prefix `loop control flow not modeled`. An annotated classified loop havocs assigned locals and assumes comparison atoms that mention them (`&&` is split; input-only pieces are dropped). Not an inductive proof. `for` binders stay loop-scoped. If/match mutation joins stay modeled (`let mut y = x; if c { y += 1; } y`) |
| Mid-block calls with no plain `@ensures` on that same-module free function, or any `&mut` argument | `body_not_modeled`. Unknown bare calls use reason prefix `mid-block expression not modeled as assignment/if/match`. A same-module free function with plain `@ensures` havocs the result and assumes the comparisons that mention it. Formals are substituted together. Nested modules and impl methods are not that callee |
| Bare `checked_*` / `overflowing_*` without peel (Option or `(T, bool)` return as the result type) | Intentional: peel with `.unwrap_or` / `.unwrap_or_default` / `.is_some()` / `.is_none()` / `.0` / `.1`; full Option/tuple values are not IR types |

CLI prints rewrite hints on `body_not_modeled` exit (pointing at
`docs/CHECK-RUST-SURFACE.md`), including a line-specific residual reason when
fold fails on a known construct (e.g. loop mutation or a mid-block unknown
call). Straight-line and if/match `let mut` reassignment is folded in
`fold_simple_lets` (linear SSA + branch join). An unannotated loop, an
unclassified loop, and a call with no plain `@ensures` stay residual.
`@loop_invariant` / `#[loop_invariant]` / `#[invariant]` assumes comparison
atoms that mention a havoc'd local. Same-module plain `@ensures` does the
same for a call result. Neither check is an inductive proof.

Signed path-param `reverse_bits`/`swap_bytes`/`count_*`/`trailing_*`/`leading_*`
use synthetic `2^64` bit-pattern map for full i64 (same as `count_ones`).

Bodies that cannot be modeled report `body_not_modeled` and exit **1**
(including SMT skipped/checked soft passes). Do not treat empty/skipped SMT as
proof.

Implementation: `crates/assura-cli/src/check/rust_body_ir/` (`mod` +
`bitops` + `width` + tests) and `should_mark_body_not_modeled` in
`check_rust.rs`. Multi-block IR temps must use unique slots across sibling
blocks (see module docs).

Encode/CE integration tests: `cargo test -p assura --test check_rust_body_ir`
(`crates/assura-cli/tests/check_rust_body_ir.rs`, split from
`cli_integration.rs` in #1352). Shared helpers live in
`crates/assura-cli/tests/common/`.

### Agent / global `--json` purity

Subcommands that accept global `--json` must emit **only** parseable JSON on
stdout for both success and error paths (exit codes still signal failure).
Do not print bare human `Error: …` lines when `--json` is set. Prefer a
stable shape such as `{"ok":false,"error":"…","message":"…"}`.

Quick check after changing a CLI error path:

```bash
cargo run -q --bin assura -- <cmd> … --json | python3 -m json.tool
```

`cargo deny check` enforces license, advisory, and source policies from
`deny.toml` (same step as the CI Fast lint job). Install with
`cargo install cargo-deny` if needed.

`check-publish-plan.sh` asserts the 13-crate library publish set and
topological order (including path **dev**-dependencies).
`check-cargo-package.sh` runs `cargo package -p <crate> --locked` for each
publishable crate so monorepo-only `include_str!` paths fail before a
release (CI job **Cargo package (publishable)**).
Refresh `MASTER-PLAN.md` crate LOC/test counts with
`bash scripts/count-crates.sh`.

When editing `.github/workflows/**` or `.github/actions/**`, also run:

```bash
actionlint -color
zizmor --config .github/zizmor.yml .github/workflows/ .github/actions/
```

When you touch `assura-smt`, the CI job **CVC5 native tests** is more
than clippy. It runs, in order:

```bash
bash scripts/check-smt-feature-matrix.sh --lint
cargo clippy -p assura-smt --features cvc5-verify --locked -- -D warnings
cargo test -p assura-smt --features cvc5-verify --locked
cargo build --bin assura --features cvc5-verify --locked
cargo run --locked --bin assura --features cvc5-verify -- check --solver cvc5 demos/libwebp-huffman.assura
```

Clippy alone misses cfg-gate mistakes the matrix lint catches, and it
misses native test or solver-demo failures. The job runs when
`crates/assura-smt/**` changes (and on schedule or workflow_dispatch).
The full gate above still includes the clippy line because default
workspace clippy does not build the native modules. The final
`cargo check --no-default-features` verifies the no-Z3 build: any code
in `assura-smt` that imports Z3 must be behind
`#[cfg(feature = "z3-verify")]` with a fallback.

For a faster local CVC5 build on macOS ARM, run `bash scripts/setup-cvc5.sh`
and export the printed `CVC5_LIB_DIR` / `CVC5_INCLUDE_DIR` before the cvc5
clippy and test commands. The script downloads the solver 1.4.2 prebuilt.
Leaving those variables unset builds solver 1.4.0 from source.

### 3. Verify demo files still parse and generate Rust

Showcase files (quick local check):

```bash
cargo run --locked --bin assura -- check demos/libwebp-huffman.assura
cargo run --locked --bin assura -- check demos/zlib-inflate.assura
cargo run --locked --bin assura -- check demos/mbedtls-x509.assura
cargo run --locked --bin assura -- check demos/taint-tracking.assura
cargo run --locked --bin assura -- check demos/heartbleed.assura
```

When you add or edit a demo, match the CI `codegen-validation` job.
`scripts/check-demos.sh --step check` is the parse and type-check step
(EXPECT FAIL demos must exit non-zero). Generated Rust must also
compile. Must-pass demos use `cargo check --all-targets` so the
generated proptest harness is compiled. EXPECT FAIL demos use plain
`cargo check`.

```bash
bash scripts/smoke-getting-started.sh
ASSURA="cargo run --locked --bin assura --" bash scripts/check-demos.sh --step check
for demo in demos/*.assura; do
  cargo run --locked --bin assura -- build --no-check "$demo"
  gen_dir="$(dirname "$demo")/generated"
  if head -n 5 "$demo" | grep -q "EXPECT FAIL"; then
    (cd "$gen_dir" && cargo check)
  else
    (cd "$gen_dir" && cargo check --all-targets)
  fi
  rm -rf "$gen_dir"
done
```

### 4. Commit

Use Conventional Commits. Squash-merge uses the **PR title** as the
main-branch subject; release-please only bumps for `feat` / `fix` /
`perf`. Put the area in parentheses, never as the type:

```
feat(parser): handle refinement types in field definitions
fix(types): A04008 skip only result.length() >= 0 on extern
docs: list demo codegen-validation in the local gate
```

| Type | When to use |
|------|-------------|
| `feat` | User-visible feature (minor pre-1.0) |
| `fix` / `perf` | User-visible bug fix or speedup (patch) |
| `docs` / `test` / `ci` / `chore` | No version bump |

Optional scopes: `parser`, `resolve`, `types`, `smt`, `codegen`, `cli`,
`lsp`, `docs`, `tests`, `ci`, `deps`. Do not write `types: …` or
`check-rust: …` as the title; those are unknown types and do not open a
release PR.

## Testing

### Unit tests

Write `#[test]` functions in the same file as the code they test:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_contract() {
        let (ast, errors) = assura_parser::parse("contract Foo { }");
        assert!(errors.is_empty());
        assert!(ast.is_some());
    }
}
```

### Fixture tests

Test `.assura` files live in `tests/fixtures/`:

- `must_compile/` -- valid contracts that must parse and type-check
- `must_reject/` -- invalid contracts annotated with `// MUST REJECT Axxxxx`
- `errors/` -- files with specific parse errors

### End-to-end tests

Full pipeline tests in `tests/e2e/` exercise parsing through verification.

### Demo files

Files under `demos/` are regression guards and teaching examples. See
[`demos/README.md`](demos/README.md) for the SHOWCASE vs EXPECT FAIL
taxonomy. Prefer showcase demos for first-time checks; `*-audit.assura`
files are intentional red. CI runs non-audit demos on every PR.

## Adding a New Compiler Pass

When adding a new crate or major feature:

1. Create `crates/assura-{name}/` with workspace-inherited metadata
2. Wire it through `assura_pipeline` (and thin CLI wrappers in
   `crates/assura-cli/src/shared.rs` / `check/` / `build.rs`). Do not
   re-chain parse/resolve/type_check in frontends.
3. Add at least one integration test that feeds output from the
   previous pass
4. Verify end-to-end: `cargo run --bin assura -- check demos/libwebp-huffman.assura`

Every new pass must be called from the pipeline. Orphan code (compiles
but is never invoked) is a bug.

## Error Codes

Error codes follow the spec (Appendix D):

| Range | Category |
|-------|----------|
| A01xxx | Syntax errors (parser) |
| A02xxx | Name resolution errors |
| A03xxx | Type errors |
| A05xxx | Linearity errors |
| A06xxx | Typestate errors |
| A07xxx | Effect errors |
| A08xxx | Information flow errors |

Use `assura explain <code>` to look up any error code.

## Code Style

- `cargo fmt` formats Rust. Do not deviate.
- `assura fmt` formats `.assura` sources. One-line brace bodies such as
  `requires { x > 0 }` expand. A clause with no braces, such as
  `decreases n`, stays on one line. `examples/` and `demos/` must pass
  `assura fmt --check`.
- `cargo clippy -- -D warnings` must pass with zero warnings
- Use `pub(crate)` for internal visibility; `pub` only for cross-crate API
- No `unwrap()` in library code (OK in tests and CLI)
- Every AST node carries a `Span` for error reporting

## Documentation

- [Tutorial](docs/TUTORIAL.md) -- getting started
- [Specification](docs/SPECIFICATION.md) -- full language spec (11,800 lines)
- [Internals](docs/INTERNALS.md) -- architecture and crate details
- [Cookbook](docs/COOKBOOK.md) -- 25 ready-to-copy contract patterns
- [Scenario Guides](docs/SCENARIOS.md) -- practical walkthroughs
- [Roadmap](docs/ROADMAP.md) -- phased development plan

## License

Dual-licensed under [MIT](LICENSE) or [Apache-2.0](LICENSE-APACHE),
at your option. By contributing, you agree to license your contribution
under the same terms.