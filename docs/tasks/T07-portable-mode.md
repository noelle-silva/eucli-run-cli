# T07 — Switch `eucli-run` to Pure Portable Mode Only (`eucli-run-cli`)

## Objective
Remove all `%APPDATA%` / OS config-dir (`dirs::config_dir`) and environment-variable config directory fallbacks from `eucli-run`, switching exclusively to **pure portable mode**:
- Explicit CLI flag `--registry <PATH>` if passed, OTHERWISE
- `<dir_of_current_exe>/registry.json` (determined via `std::env::current_exe()?.parent()`).

## Scope
Edit ONLY:
- `Cargo.toml` (remove `dirs` dependency; update `Cargo.lock`)
- `src/error.rs` (replace `ConfigDirNotFound` with `ExeDirNotFound` `"cannot determine executable directory for portable registry"`)
- `src/registry.rs` (update `resolve_registry_path` and unit tests)
- `tests/cli_integration.rs` (add test verifying default portable path resolves next to binary when `--registry` is omitted, and ensure no `%APPDATA%` dependency)
- `docs/ARCHITECTURE.md` (update Section 2 to document pure portable mode)
- `README.md` (update configuration section to document pure portable mode)

## Exact Functional Requirements

1. **Remove `dirs` crate**:
   - Remove `dirs = "5"` from `Cargo.toml`.

2. **`resolve_registry_path(explicit: Option<&Path>) -> Result<PathBuf>` in `src/registry.rs`**:
   - If `explicit` is `Some(p)`: return `Ok(p.to_path_buf())`.
   - Else:
     ```rust
     let exe = std::env::current_exe().map_err(|source| EucliRunError::Io {
         context: "locate current executable".to_string(),
         source,
     })?;
     let exe_dir = exe.parent().ok_or(EucliRunError::ExeDirNotFound)?;
     Ok(exe_dir.join("registry.json"))
     ```
   - Do **NOT** read `EUCLI_RUN_REGISTRY`, `EUCLI_RUN_CONFIG_DIR`, `APPDATA`, or `HOME`. Pure portable mode only!

3. **Tests**:
   - In `src/registry.rs`:
     - Test `resolve_registry_path(Some(p))` returns `p`.
     - Test `resolve_registry_path(None)` returns `<current_exe_parent>/registry.json` (and verify file name is `registry.json` and parent matches `std::env::current_exe().unwrap().parent().unwrap()`).
   - In `tests/cli_integration.rs`:
     - Copy the compiled binary `env!("CARGO_BIN_EXE_eucli-run")` into a fresh `TempDir` (`portable_dir/eucli-run.exe` on Windows or `portable_dir/eucli-run` on Unix), run it WITHOUT `--registry` (`register`, `list`, `path`), and assert that `portable_dir/registry.json` is created right next to the copied executable!

## Verification
```powershell
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```
All 4 commands MUST pass with zero warnings.

## Git Commit
Stage explicit modified paths (`Cargo.toml`, `Cargo.lock`, `src/error.rs`, `src/registry.rs`, `tests/cli_integration.rs`, `docs/ARCHITECTURE.md`, `README.md`) and commit with message:
`refactor(config): enforce pure portable registry next to executable`
