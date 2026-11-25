# T04 — Implement Action Manifest Discovery & Parser (`src/manifest.rs`)

## Objective
Implement `src/manifest.rs` completely according to `docs/ARCHITECTURE.md` (Section 3) and the exact public function signatures already declared in `src/manifest.rs`.

## Scope
**ONLY edit `src/manifest.rs`.** Do NOT modify any other file.

## Functional Requirements

1. **`CANDIDATE_MANIFESTS`**
   Keep exact constant:
   ```rust
   pub const CANDIDATE_MANIFESTS: &[&str] = &[
       "eucli-run.json",
       ".eucli-run/actions.json",
       ".fast-window-dev-protocol/fast-window-dev-protocol.json",
   ];
   ```

2. **`discover_manifest(repo_root: &Path, explicit_manifest: Option<&str>) -> Result<PathBuf>`**
   - Validate `repo_root.is_dir()` -> else `Err(EucliRunError::RepoDirNotFound(...))`.
   - If `explicit_manifest` is `Some(raw)`:
     - Trim `raw`. If empty -> `Err(EucliRunError::ManifestNotFound(...))`.
     - Let `p = PathBuf::from(trimmed)`; if relative, `repo_root.join(p)`, else `p`.
     - If `candidate.is_file()`, return `Ok(normalize_lexical(&candidate))`, else `Err(EucliRunError::ManifestNotFound(...))`.
   - Else iterate `CANDIDATE_MANIFESTS` in order:
     - Let `candidate = repo_root.join(rel)`.
     - If `candidate.is_file()`, return `Ok(normalize_lexical(&candidate))`.
   - If none match, return `Err(EucliRunError::ManifestNotFound(repo_root.display().to_string()))`.

3. **`load_manifest(manifest_path: &Path) -> Result<LoadedManifest>`**
   - Read UTF-8 content from `manifest_path`. Parse as `serde_json::Value` (parse error -> `EucliRunError::InvalidManifest`).
   - Top-level value MUST be a JSON object (`Value::Object`).
   - Determine `manifest_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."))`.
   - Top-level `cwd`:
     - If key `"cwd"` is absent or `Value::Null`: `default_cwd = normalize_lexical(manifest_dir)`.
     - If key `"cwd"` is `Value::String(s)`: resolve `s` (if `Path::new(s).is_absolute()`, use as-is; else `manifest_dir.join(s)`), lexically normalize (no `\\?\` UNC prefix).
     - Otherwise: return `InvalidManifest`.
   - Unknown top-level fields (`$comment`, `runner`, etc.) MUST be silently ignored.
   - `actions`:
     - If absent or `Value::Null`: empty `BTreeMap`.
     - If not `Value::Object`: return `InvalidManifest`.
     - For each `(action_name, raw_val)` in `actions`:
       - If `action_name.trim().is_empty()`: return `InvalidManifest`.
       - If `raw_val` is `Value::String(cmd)`:
         - `ActionDef { command: cmd, cwd: default_cwd.clone(), env: BTreeMap::new(), artifact: BTreeMap::new() }`.
       - Else if `raw_val` is `Value::Object(obj)`:
         - `command`: if present and not `Null`, MUST be `Value::String` (else `InvalidManifest`); default `""`.
         - `cwd`: if present and not `Null`, MUST be `Value::String` (else `InvalidManifest`), resolved relative to `manifest_dir` (or absolute if absolute); default `default_cwd.clone()`.
         - `env`: if present and not `Null`, MUST be `Value::Object`; every key must be non-empty and not contain `'='` or `'\0'`; every value MUST be `Value::String` (else `InvalidManifest`).
         - `artifact`: if present and not `Null`, MUST be `Value::Object`; every key must be non-empty; every value MUST be `Value::String` (else `InvalidManifest`).
         - Unknown action keys (such as `storePackage`) MUST be silently ignored.
       - Else: return `InvalidManifest`.
   - Return `LoadedManifest { manifest_path: normalize_lexical(manifest_path), default_cwd, actions }`.

4. **Lexical path normalization helper (`normalize_lexical`)**
   - Collapse `.` and normal `..` components without touching the filesystem and without adding Windows `\\?\` verbatim prefixes.

## Unit Tests Required (in `src/manifest.rs` `#[cfg(test)] mod tests`)
Cover at minimum:
- Discovery priority: `eucli-run.json` beats `.eucli-run/actions.json` beats `.fast-window-dev-protocol/fast-window-dev-protocol.json`; explicit override beats all.
- Missing manifest returns `ManifestNotFound`.
- Parsing legacy `fast-window-dev-protocol.json` (with `$comment`, `runner`, string actions, object actions with `storePackage: true` and `storePackage: { form, outDir }`, `artifact` map) succeeds cleanly and sets `default_cwd` to `.fast-window-dev-protocol/`.
- Parsing `eucli-run.json` with custom top-level `cwd`, per-action `cwd` override, and `env` map.
- Invalid forms rejected with `InvalidManifest`: non-object root, non-object `actions`, array/number action definition, non-string `command`, non-string `artifact` value, non-string `env` value, invalid `env` key containing `=`.

## Verification
```powershell
cargo test manifest
cargo clippy --all-targets
```
All tests in `manifest` MUST pass with zero warnings in `src/manifest.rs`.

## Git Commit
Stage `src/manifest.rs` and commit on the current branch with message:
`feat(manifest): implement action manifest discovery and parser`
