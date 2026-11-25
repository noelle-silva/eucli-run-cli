# T02 — Rust Crate Scaffold, Shared Types & Module Stubs (`eucli-run-cli`)

## Objective
Initialize the Rust crate for `eucli-run` with `Cargo.toml`, error definitions, shared data types, and compile-ready module stubs with exact public signatures so Phase 3 tasks (`T03`, `T04`, `T05`) can implement `registry.rs`, `manifest.rs`, and `executor.rs` in parallel with **zero merge conflicts**.

Read `docs/ARCHITECTURE.md` first for full context.

## Files to Create

### 1. `Cargo.toml`
- `[package]`
  - `name = "eucli-run-cli"`
  - `version = "0.1.0"`
  - `edition = "2021"`
- `[[bin]]`
  - `name = "eucli-run"`
  - `path = "src/main.rs"`
- `[dependencies]`
  - `clap = { version = "4", features = ["derive"] }`
  - `serde = { version = "1", features = ["derive"] }`
  - `serde_json = "1"`
  - `dirs = "5"`
  - `thiserror = "2"`
  - `uuid = { version = "1", features = ["v4"] }`
- `[dev-dependencies]`
  - `tempfile = "3"`

### 2. `src/error.rs`
Define `pub type Result<T> = std::result::Result<T, EucliRunError>;` and `#[derive(Debug, thiserror::Error)] pub enum EucliRunError`:
- `#[error("invalid repository id: {0}")] InvalidRepoId(String)`
- `#[error("repository path must be absolute: {0}")] PathNotAbsolute(String)`
- `#[error("repository directory does not exist: {0}")] RepoDirNotFound(String)`
- `#[error("repository not registered: {0}")] RepoNotRegistered(String)`
- `#[error("action manifest not found for repository: {0}")] ManifestNotFound(String)`
- `#[error("invalid action manifest ({path}): {message}")] InvalidManifest { path: String, message: String }`
- `#[error("invalid registry file ({path}): {message}")] InvalidRegistry { path: String, message: String }`
- `#[error("action not defined: {action} (available: {available})")] ActionNotFound { action: String, available: String }`
- `#[error("action command is empty: {0}")] EmptyActionCommand(String)`
- `#[error("failed to execute action: {0}")] ExecutionFailed(String)`
- `#[error("cannot determine default config directory")] ConfigDirNotFound`
- `#[error("io error ({context}): {source}")] Io { context: String, #[source] source: std::io::Error }`

### 3. `src/types.rs`
Define exact shared structs (all deriving `Debug, Clone, PartialEq, Eq` where applicable, plus `Serialize, Deserialize`):
- `pub const REGISTRY_VERSION: u32 = 1;`
- `pub const RECEIPT_CONTRACT_VERSION: u32 = 1;`
- `pub const DEFAULT_RECEIPT_PREFIX: &str = "EUCLI-RUN-RECEIPT: ";`
- `RegistryFile`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
  pub struct RegistryFile {
      pub version: u32,
      pub repos: BTreeMap<String, RepoEntry>,
  }
  ```
- `RepoEntry`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
  pub struct RepoEntry {
      pub path: String,
      #[serde(default)]
      pub manifest: Option<String>,
  }
  ```
- `RegisterOutcome`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
  pub struct RegisterOutcome {
      pub id: String,
      pub path: PathBuf,
      pub manifest: Option<String>,
      pub previous_path: Option<String>,
  }
  ```
- `ResolvedRepo`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub struct ResolvedRepo {
      pub id: String,
      pub root_dir: PathBuf,
      pub manifest_path: PathBuf,
  }
  ```
- `RepoInspection`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
  #[serde(rename_all = "camelCase")]
  pub struct RepoInspection {
      pub id: String,
      pub path: String,
      pub ok: bool,
      pub manifest: Option<String>,
      pub actions_count: usize,
      pub error: Option<String>,
  }
  ```
- `ImportSummary`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq, Serialize)]
  #[serde(rename_all = "camelCase")]
  pub struct ImportSummary {
      pub imported: Vec<String>,
      pub skipped: Vec<(String, String)>,
  }
  ```
- `ActionDef`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub struct ActionDef {
      pub command: String,
      pub cwd: PathBuf,
      pub env: BTreeMap<String, String>,
      pub artifact: BTreeMap<String, String>,
  }
  ```
- `LoadedManifest`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub struct LoadedManifest {
      pub manifest_path: PathBuf,
      pub default_cwd: PathBuf,
      pub actions: BTreeMap<String, ActionDef>,
  }
  ```
- `ReceiptData` & `Receipt`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  pub struct ReceiptData {
      pub result: serde_json::Value,
      pub artifact: BTreeMap<String, String>,
  }

  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  #[serde(rename_all = "camelCase")]
  pub struct Receipt {
      pub contract_version: u32,
      pub repo: String,
      pub action: String,
      pub status: String,
      pub exit_code: Option<i32>,
      pub error: String,
      pub data: ReceiptData,
  }
  ```
- `ExecOptions`:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub struct ExecOptions {
      pub stream_stdout: bool,
      pub stream_stderr: bool,
      pub extra_args: Vec<String>,
  }
  ```
- `ExecResult`:
  ```rust
  #[derive(Debug, Clone, PartialEq)]
  pub struct ExecResult {
      pub receipt: Receipt,
      pub raw_stdout_ended_with_newline: bool,
      pub raw_stdout_was_empty: bool,
  }
  ```

### 4. `src/lib.rs`
Declare and export all modules:
```rust
pub mod cli;
pub mod error;
pub mod executor;
pub mod manifest;
pub mod registry;
pub mod types;
```

### 5. Module Stubs (so `cargo check` passes cleanly and Phase 3 has exact signatures)
Create stub implementations using `todo!()` for:
- `src/registry.rs`:
  - `pub fn is_safe_repo_id(id: &str) -> bool`
  - `pub fn resolve_registry_path(explicit: Option<&Path>) -> Result<PathBuf>`
  - `pub fn load_registry(registry_path: &Path) -> Result<RegistryFile>`
  - `pub fn save_registry(registry_path: &Path, registry: &RegistryFile) -> Result<()>`
  - `pub fn register_repo(registry_path: &Path, id: &str, repo_dir: &Path, manifest: Option<&str>) -> Result<RegisterOutcome>`
  - `pub fn unregister_repo(registry_path: &Path, id: &str) -> Result<RepoEntry>`
  - `pub fn resolve_repo(registry_path: &Path, id: &str) -> Result<ResolvedRepo>`
  - `pub fn inspect_all_repos(registry_path: &Path) -> Result<Vec<RepoInspection>>`
  - `pub fn import_legacy_registry(registry_path: &Path, legacy_file: &Path, strict: bool) -> Result<ImportSummary>`
- `src/manifest.rs`:
  - `pub const CANDIDATE_MANIFESTS: &[&str] = &["eucli-run.json", ".eucli-run/actions.json", ".fast-window-dev-protocol/fast-window-dev-protocol.json"];`
  - `pub fn discover_manifest(repo_root: &Path, explicit_manifest: Option<&str>) -> Result<PathBuf>`
  - `pub fn load_manifest(manifest_path: &Path) -> Result<LoadedManifest>`
- `src/executor.rs`:
  - `pub fn parse_json_output(stdout: &str) -> serde_json::Value`
  - `pub fn extract_artifact(spec: &BTreeMap<String, String>, result: &serde_json::Value) -> BTreeMap<String, String>`
  - `pub fn failure_receipt(repo: &str, action: &str, error: impl Into<String>) -> Receipt`
  - `pub fn format_receipt_line(prefix: &str, receipt: &Receipt) -> Result<String>`
  - `pub fn execute_action(repo: &str, action_name: &str, action: &ActionDef, options: &ExecOptions) -> Result<ExecResult>`
- `src/cli.rs`:
  - `pub fn run_from_args<I, T>(args: I) -> i32 where I: IntoIterator<Item = T>, T: Into<std::ffi::OsString> + Clone` (stub returning 0)
- `src/main.rs`:
  - Calls `std::process::exit(eucli_run_cli::cli::run_from_args(std::env::args_os()));`

### 6. Unit tests in `src/types.rs`
Add basic serialization round-trip unit tests for `RegistryFile` and `Receipt` (verifying `camelCase` JSON keys match `docs/ARCHITECTURE.md`).

## Constraints
- Do NOT implement the body of `registry.rs`, `manifest.rs`, `executor.rs`, or `cli.rs` beyond the stub signatures.
- Do NOT modify `legacy/` or `docs/`.

## Verification
```powershell
cargo check --all-targets
cargo test
```
Both MUST pass with zero warnings (`cargo check` clean; you may put `#[allow(unused_variables)]` on stub bodies).

## Git Commit
Stage Cargo files (`Cargo.toml`, `Cargo.lock`) and `src/`, commit on the current branch with message:
`feat: scaffold Rust crate, shared types, and module interfaces`
