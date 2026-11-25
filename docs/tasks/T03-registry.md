# T03 — Implement Repository Registry (`src/registry.rs`)

## Objective
Implement `src/registry.rs` completely according to `docs/ARCHITECTURE.md` (Section 2) and the exact public function signatures already declared in `src/registry.rs`.

## Scope
**ONLY edit `src/registry.rs`.** Do NOT modify `Cargo.toml`, `src/lib.rs`, `src/types.rs`, `src/error.rs`, `src/manifest.rs`, `src/executor.rs`, `src/cli.rs`, `src/main.rs`, `legacy/`, or `docs/`.

## Functional Requirements

1. **`is_safe_repo_id(id: &str) -> bool`**
   - Return `false` if `id.is_empty()` or `id == "."` or `id == ".."`.
   - Return `true` iff every byte `b` in `id.as_bytes()` satisfies `b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')`.

2. **`resolve_registry_path(explicit: Option<&Path>) -> Result<PathBuf>`**
   - Priority 1: If `explicit` is `Some(p)`, return `Ok(p.to_path_buf())`.
   - Priority 2: If `std::env::var("EUCLI_RUN_REGISTRY")` is `Ok(v)` and `!v.trim().is_empty()`, return `Ok(PathBuf::from(v.trim()))`.
   - Priority 3: Determine `config_dir`:
     - If `std::env::var("EUCLI_RUN_CONFIG_DIR")` is `Ok(v)` and `!v.trim().is_empty()`, use `PathBuf::from(v.trim())`.
     - Else use `dirs::config_dir().ok_or(EucliRunError::ConfigDirNotFound)?.join("eucli-run")`.
   - Return `Ok(config_dir.join("registry.json"))`.

3. **`load_registry(registry_path: &Path) -> Result<RegistryFile>`**
   - If `!registry_path.exists()`, return `Ok(RegistryFile { version: REGISTRY_VERSION, repos: BTreeMap::new() })`.
   - Read UTF-8 text and parse JSON as `RegistryFile`.
   - Validate:
     - `file.version == REGISTRY_VERSION` (otherwise `InvalidRegistry`).
     - For every `(id, entry)` in `&file.repos`:
       - `is_safe_repo_id(id)` MUST be true (otherwise `InvalidRegistry`).
       - `Path::new(&entry.path).is_absolute()` MUST be true (otherwise `InvalidRegistry`).
   - Return `Ok(file)`.

4. **`save_registry(registry_path: &Path, registry: &RegistryFile) -> Result<()>`**
   - Create parent directory if present (`std::fs::create_dir_all`).
   - Serialize with `serde_json::to_string_pretty` and append `"\n"`.
   - Write to `registry_path`.

5. **`register_repo(registry_path: &Path, id: &str, repo_dir: &Path, manifest: Option<&str>) -> Result<RegisterOutcome>`**
   - Validate `is_safe_repo_id(id)` -> else `Err(EucliRunError::InvalidRepoId(...))`.
   - Validate `repo_dir.is_absolute()` -> else `Err(EucliRunError::PathNotAbsolute(...))`.
   - Validate `repo_dir.is_dir()` -> else `Err(EucliRunError::RepoDirNotFound(...))`.
   - Normalize `repo_dir`: use `clean_path` / keep clean absolute path (`dunce`-free: do NOT introduce Windows `\\?\` verbatim UNC prefixes! If `repo_dir` is already absolute, normalize path components `.`/`..` lexically without adding `\\?\`).
   - Validate manifest exists and parses:
     - Call `crate::manifest::discover_manifest(&normalized, manifest)?` and `crate::manifest::load_manifest(&manifest_path)?`.
     - Note: in unit tests for `registry.rs` during Phase 3, `manifest.rs` may still be a stub (`todo!()`)! Therefore, **also** write a private helper or check: WAIT — `manifest.rs` IS a stub during Phase 3 parallel execution!
     - **CRITICAL PARALLEL-BUILD RULE**: Because T03 (`registry.rs`) and T04 (`manifest.rs`) run in parallel on separate branches, T03 MUST NOT rely on `crate::manifest::discover_manifest` or `crate::manifest::load_manifest` being implemented yet in its own unit tests OR during Phase 3 compilation!
     - Instead, inside `src/registry.rs`, implement `verify_repo_manifest_exists(repo_root: &Path, explicit_manifest: Option<&str>) -> Result<PathBuf>`:
       - Check `explicit_manifest` (if `Some(m)`: resolve relative to `repo_root` if relative; must be a file, else `ManifestNotFound`).
       - Else check `crate::manifest::CANDIDATE_MANIFESTS` in order; return the first existing file path, else `ManifestNotFound`.
       - Also verify the discovered file is readable valid JSON object with no syntax errors (parse as `serde_json::Value`, assert `is_object()`, else `InvalidManifest`).
       - (In Phase 4, `cli.rs` will also call `crate::manifest::load_manifest` for full action validation!)
     - This makes `src/registry.rs` 100% self-contained and testable in isolation during Phase 3!
   - Load existing registry, capture `previous_path`, insert `RepoEntry { path: normalized_str, manifest: manifest.map(str::to_string) }`, save registry, return `RegisterOutcome`.

6. **`unregister_repo(registry_path: &Path, id: &str) -> Result<RepoEntry>`**
   - Validate `is_safe_repo_id(id)`.
   - Load registry; remove `id` (if missing -> `Err(EucliRunError::RepoNotRegistered(id.to_string()))`).
   - Save updated registry and return removed `RepoEntry`.

7. **`resolve_repo(registry_path: &Path, id: &str) -> Result<ResolvedRepo>`**
   - Load registry; find `id` (if missing -> `Err(EucliRunError::RepoNotRegistered(id.to_string()))`).
   - Verify `PathBuf::from(&entry.path).is_dir()` -> else `RepoDirNotFound`.
   - Locate manifest via `verify_repo_manifest_exists(&root_dir, entry.manifest.as_deref())?`.
   - Return `ResolvedRepo { id, root_dir, manifest_path }`.

8. **`inspect_all_repos(registry_path: &Path) -> Result<Vec<RepoInspection>>`**
   - Load registry. Iterate `repos` in sorted `BTreeMap` order.
   - For each `(id, entry)`, check directory existence, manifest discovery, and count actions (`actions` object key count if valid JSON object, else error).
   - Never short-circuit on a single broken repo: record `ok: false, error: Some(err.to_string())` and continue.

9. **`import_legacy_registry(registry_path: &Path, legacy_file: &Path, strict: bool) -> Result<ImportSummary>`**
   - Read and parse `legacy_file` as JSON; expect top-level object with `"apps"` JSON object mapping `id -> abs_path_str`. Otherwise return `InvalidRegistry`.
   - Load current registry once.
   - Iterate `apps` in sorted key order:
     - Validate `is_safe_repo_id`, absolute path, directory exists, and manifest exists/valid JSON.
     - On validation failure:
       - If `strict == true`: return the error immediately **without writing** `registry_path`.
       - If `strict == false`: push `(id, err.to_string())` to `summary.skipped` and continue.
     - On success: insert into registry map and push `id` to `summary.imported`.
   - Save updated registry and return `summary`.

## Unit Tests Required (in `src/registry.rs` `#[cfg(test)] mod tests`)
Cover at minimum:
- `is_safe_repo_id` valid and invalid cases (empty, `.`, `..`, slashes, spaces, valid hyphens/underscores/dots).
- `load_registry` on missing file (returns empty v1), valid file, bad version, relative path, unsafe id, invalid JSON.
- `register_repo` creates parent dirs, writes sorted JSON with trailing newline, rejects relative path / missing dir / missing manifest without touching disk, updates existing entry and reports `previous_path`.
- `unregister_repo` removes existing entry and errors on missing entry.
- `resolve_repo` succeeds for valid entry, errors for unregistered / deleted dir / deleted manifest.
- `inspect_all_repos` reports mix of `ok: true` and `ok: false` entries in sorted order with accurate `actions_count`.
- `import_legacy_registry` in both non-strict (imports valid, skips broken) and strict (rejects all without writing) modes.

## Verification
```powershell
cargo test registry
cargo clippy --all-targets
```
All tests in `registry` MUST pass with zero compiler/clippy warnings in `src/registry.rs`.

## Git Commit
Stage `src/registry.rs` and commit on the current branch with message:
`feat(registry): implement repository registry and legacy import`
