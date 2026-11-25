# T06 — Wire CLI, Integration Tests & README (`eucli-run-cli`)

## Objective
Implement `src/cli.rs`, finalize `src/main.rs`, add comprehensive end-to-end CLI integration tests in `tests/cli_integration.rs`, and write a concise `README.md`.

Read `docs/ARCHITECTURE.md` (especially Section 5) and inspect `src/registry.rs`, `src/manifest.rs`, and `src/executor.rs` first.

## Scope
Edit/create ONLY:
- `src/cli.rs`
- `src/main.rs`
- `src/registry.rs` (ONLY if needed to tighten manifest validation using `crate::manifest::load_manifest` now that both are merged)
- `tests/cli_integration.rs`
- `README.md`

## Functional Requirements

### 1. `src/cli.rs` (using `clap` derive)
Implement the exact CLI defined in `docs/ARCHITECTURE.md` Section 5:
- Top-level `Cli`:
  - `#[arg(long, global = true)] pub registry: Option<PathBuf>`
  - `#[command(subcommand)] pub command: Commands`
- Subcommands:
  - `Register { id: String, path: PathBuf, #[arg(long)] manifest: Option<String> }`
    - Also validate manifest thoroughly via `manifest::load_manifest` before saving (or after resolving) so malformed action dictionaries are rejected on register!
    - Print human-readable confirmation to stdout (`Registered <id> -> <path>` or `Updated <id>: <prev> -> <path>`).
  - `Unregister { id: String }`
    - Remove from registry and print confirmation.
  - `List { #[arg(long)] json: bool }`
    - Inspect all registered repos.
    - If `--json`: print `serde_json::to_string_pretty(&inspections)`.
    - Else: print header with registry path and total count, then `[OK]  <id>  <path> (<n> actions)` or `[ERR] <id>  <error>`.
    - Return exit code `1` if any item has `!item.ok`, else `0`.
  - `Path { id: String }`
    - Resolve `<id>` and print ONLY `resolved.root_dir.display()` followed by `\n` to stdout.
  - `Actions { id: String, #[arg(long)] json: bool }`
    - Resolve `<id>`, load manifest, list sorted action names (with command string in text mode, or JSON array/map in `--json` mode).
  - `Run { id: String, action: String, #[arg(long)] receipt: bool, #[arg(long, default_value = DEFAULT_RECEIPT_PREFIX)] receipt_prefix: String, #[arg(long)] json: bool, #[arg(last = true)] extra_args: Vec<String> }`
    - Resolve `<id>` -> load manifest -> look up `action`.
    - If resolution / manifest load / action lookup fails:
      - If `json` is true: print compact `failure_receipt` JSON + `\n` to stdout, return exit code `1`.
      - Else if `receipt` is true: print `format_receipt_line(&receipt_prefix, &failure_receipt)` to stdout, print error to stderr, return exit code `1`.
      - Else: print error to stderr, return exit code `1`.
    - Execute via `executor::execute_action` with `stream_stdout = !json`, `stream_stderr = true`, `extra_args`.
    - If `json` is true: print compact `exec_result.receipt` JSON + `\n` to stdout.
    - Else if `receipt` is true:
      - If `!exec_result.raw_stdout_was_empty && !exec_result.raw_stdout_ended_with_newline`, write `\n` to stdout first.
      - Write `format_receipt_line(&receipt_prefix, &exec_result.receipt)` to stdout.
    - Exit code: `0` if `receipt.status == "succeeded"`, else `receipt.exit_code.filter(|&c| c != 0).unwrap_or(1)`.
  - `ImportLegacy { file: PathBuf, #[arg(long)] strict: bool }`
    - Call `registry::import_legacy_registry`.
    - Print summary of imported count and any skipped entries (warnings to stderr).
- Error handling: print clean `eucli-run: <error>` to stderr and return exit code `1`.

### 2. `tests/cli_integration.rs`
Invoke the compiled `eucli-run` binary (`env!("CARGO_BIN_EXE_eucli-run")`) using isolated temp directories and `--registry <temp>/registry.json`. Test at minimum:
1. Full lifecycle: `register`, `list`, `list --json`, `path`, `actions`, `run` (plain, `--receipt`, `--receipt --receipt-prefix "FAST-WINDOW-DEV-RECEIPT: "`, `--json`), `unregister`.
2. Legacy `.fast-window-dev-protocol/fast-window-dev-protocol.json` repo: auto-discovery, `cwd` set to `.fast-window-dev-protocol`, JSON output + dotted `artifact` extraction, ignoring legacy `runner` & `storePackage` fields.
3. Failure modes: unregistered repo, undefined action (verifies failure receipt emitted under `--receipt` and `--json` with non-zero exit code), non-zero child command exit code propagation, broken registered repo causes `list` to exit non-zero.
4. `import-legacy` in both non-strict and `--strict` modes.
5. Running from a completely unrelated working directory (`temp_other_dir`) confirms location-agnostic execution.

### 3. `README.md`
Concise usage documentation covering installation (`cargo install --path .`), configuration (`EUCLI_RUN_REGISTRY` / `EUCLI_RUN_CONFIG_DIR`), manifest discovery & schema, all subcommands, and receipt contract.

## Verification
```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```
All tests and clippy checks MUST pass with zero warnings.

## Git Commit
Stage modified/created files and commit on the current branch with message:
`feat(cli): wire eucli-run CLI, integration tests, and README`
