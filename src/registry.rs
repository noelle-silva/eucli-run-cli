//! Repository registration, registry persistence, and repository lookup.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::error::{EucliRunError, Result};
use crate::manifest::CANDIDATE_MANIFESTS;
use crate::types::{
    ImportSummary, RegisterOutcome, RegistryFile, RepoEntry, RepoInspection, ResolvedRepo,
    REGISTRY_VERSION,
};

/// Returns `true` when `id` is safe to use as a registry key.
pub fn is_safe_repo_id(id: &str) -> bool {
    if id.is_empty() || id == "." || id == ".." {
        return false;
    }
    id.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// Resolves the active registry file path from flags, environment, and platform defaults.
pub fn resolve_registry_path(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(path.to_path_buf());
    }

    if let Ok(value) = std::env::var("EUCLI_RUN_REGISTRY") {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }

    let config_dir = match std::env::var("EUCLI_RUN_CONFIG_DIR") {
        Ok(value) if !value.trim().is_empty() => PathBuf::from(value.trim()),
        _ => dirs::config_dir()
            .ok_or(EucliRunError::ConfigDirNotFound)?
            .join("eucli-run"),
    };
    Ok(config_dir.join("registry.json"))
}

/// Loads the registry file, returning an empty v1 registry when it does not exist.
pub fn load_registry(registry_path: &Path) -> Result<RegistryFile> {
    if !registry_path.exists() {
        return Ok(RegistryFile {
            version: REGISTRY_VERSION,
            repos: BTreeMap::new(),
        });
    }

    let text = read_text(registry_path, "registry file")?;
    let file: RegistryFile = serde_json::from_str(&text)
        .map_err(|error| invalid_registry(registry_path, format!("invalid JSON: {error}")))?;
    validate_registry(registry_path, &file)?;
    Ok(file)
}

/// Persists the registry file as pretty JSON with a trailing newline.
pub fn save_registry(registry_path: &Path, registry: &RegistryFile) -> Result<()> {
    if let Some(parent) = registry_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|source| EucliRunError::Io {
                context: format!("creating registry directory {}", parent.display()),
                source,
            })?;
        }
    }

    let mut json = serde_json::to_string_pretty(registry).map_err(|error| {
        invalid_registry(
            registry_path,
            format!("failed to serialize registry: {error}"),
        )
    })?;
    json.push('\n');

    std::fs::write(registry_path, json).map_err(|source| EucliRunError::Io {
        context: format!("writing registry {}", registry_path.display()),
        source,
    })
}

/// Validates and registers a repository, returning what changed.
pub fn register_repo(
    registry_path: &Path,
    id: &str,
    repo_dir: &Path,
    manifest: Option<&str>,
) -> Result<RegisterOutcome> {
    if !is_safe_repo_id(id) {
        return Err(EucliRunError::InvalidRepoId(id.to_string()));
    }
    if !repo_dir.is_absolute() {
        return Err(EucliRunError::PathNotAbsolute(
            repo_dir.display().to_string(),
        ));
    }
    if !repo_dir.is_dir() {
        return Err(EucliRunError::RepoDirNotFound(
            repo_dir.display().to_string(),
        ));
    }

    let normalized = normalize_lexical(repo_dir);
    verify_repo_manifest_exists(&normalized, manifest)?;

    let mut registry = load_registry(registry_path)?;
    let previous_path = registry
        .repos
        .insert(
            id.to_string(),
            RepoEntry {
                path: path_to_string(&normalized),
                manifest: manifest.map(str::to_string),
            },
        )
        .map(|previous| previous.path);
    save_registry(registry_path, &registry)?;

    Ok(RegisterOutcome {
        id: id.to_string(),
        path: normalized,
        manifest: manifest.map(str::to_string),
        previous_path,
    })
}

/// Removes a repository from the registry and returns its previous entry.
pub fn unregister_repo(registry_path: &Path, id: &str) -> Result<RepoEntry> {
    if !is_safe_repo_id(id) {
        return Err(EucliRunError::InvalidRepoId(id.to_string()));
    }

    let mut registry = load_registry(registry_path)?;
    let removed = registry
        .repos
        .remove(id)
        .ok_or_else(|| EucliRunError::RepoNotRegistered(id.to_string()))?;
    save_registry(registry_path, &registry)?;
    Ok(removed)
}

/// Resolves a registered repository to its root directory and manifest path.
pub fn resolve_repo(registry_path: &Path, id: &str) -> Result<ResolvedRepo> {
    let registry = load_registry(registry_path)?;
    let entry = registry
        .repos
        .get(id)
        .ok_or_else(|| EucliRunError::RepoNotRegistered(id.to_string()))?;

    let root_dir = PathBuf::from(&entry.path);
    if !root_dir.is_dir() {
        return Err(EucliRunError::RepoDirNotFound(entry.path.clone()));
    }
    let root_dir = normalize_lexical(&root_dir);
    let manifest_path = verify_repo_manifest_exists(&root_dir, entry.manifest.as_deref())?;

    Ok(ResolvedRepo {
        id: id.to_string(),
        root_dir,
        manifest_path,
    })
}

/// Inspects every registered repository without short-circuiting on failures.
pub fn inspect_all_repos(registry_path: &Path) -> Result<Vec<RepoInspection>> {
    let registry = load_registry(registry_path)?;
    Ok(registry
        .repos
        .iter()
        .map(|(id, entry)| inspect_repo(id, entry))
        .collect())
}

/// Imports a legacy `app-registry.json` into the current registry.
pub fn import_legacy_registry(
    registry_path: &Path,
    legacy_file: &Path,
    strict: bool,
) -> Result<ImportSummary> {
    let text = read_text(legacy_file, "legacy registry")?;
    let legacy: Value = serde_json::from_str(&text)
        .map_err(|error| invalid_registry(legacy_file, format!("invalid JSON: {error}")))?;
    let apps = legacy
        .get("apps")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid_registry(legacy_file, "missing top-level `apps` object"))?;

    let mut apps: Vec<(&String, &Value)> = apps.iter().collect();
    apps.sort_by(|left, right| left.0.cmp(right.0));

    let mut registry = load_registry(registry_path)?;
    let mut summary = ImportSummary {
        imported: Vec::new(),
        skipped: Vec::new(),
    };

    for (id, raw_path) in apps {
        match legacy_app_entry(id, raw_path, legacy_file) {
            Ok(entry) => {
                registry.repos.insert(id.clone(), entry);
                summary.imported.push(id.clone());
            }
            Err(error) if strict => return Err(error),
            Err(error) => summary.skipped.push((id.clone(), error.to_string())),
        }
    }

    save_registry(registry_path, &registry)?;
    Ok(summary)
}

/// Validates a loaded registry against the v1 schema.
fn validate_registry(registry_path: &Path, file: &RegistryFile) -> Result<()> {
    if file.version != REGISTRY_VERSION {
        return Err(invalid_registry(
            registry_path,
            format!(
                "unsupported version {} (expected {REGISTRY_VERSION})",
                file.version
            ),
        ));
    }

    for (id, entry) in &file.repos {
        if !is_safe_repo_id(id) {
            return Err(invalid_registry(
                registry_path,
                format!("invalid repository id: {id}"),
            ));
        }
        if !Path::new(&entry.path).is_absolute() {
            return Err(invalid_registry(
                registry_path,
                format!("repository path must be absolute: {}", entry.path),
            ));
        }
    }
    Ok(())
}

/// Builds the inspection snapshot for one registry entry, capturing failures as data.
fn inspect_repo(id: &str, entry: &RepoEntry) -> RepoInspection {
    match inspect_entry(entry) {
        Ok((manifest_path, actions_count)) => RepoInspection {
            id: id.to_string(),
            path: entry.path.clone(),
            ok: true,
            manifest: Some(path_to_string(&manifest_path)),
            actions_count,
            error: None,
        },
        Err(error) => RepoInspection {
            id: id.to_string(),
            path: entry.path.clone(),
            ok: false,
            manifest: None,
            actions_count: 0,
            error: Some(error.to_string()),
        },
    }
}

/// Resolves one entry and counts its actions, failing fast on the first problem.
fn inspect_entry(entry: &RepoEntry) -> Result<(PathBuf, usize)> {
    let root_dir = PathBuf::from(&entry.path);
    if !root_dir.is_dir() {
        return Err(EucliRunError::RepoDirNotFound(entry.path.clone()));
    }

    let root_dir = normalize_lexical(&root_dir);
    let manifest_path = locate_manifest_path(&root_dir, entry.manifest.as_deref())?;
    let manifest = read_manifest_object(&manifest_path)?;
    let actions_count = count_manifest_actions(&manifest_path, &manifest)?;
    Ok((manifest_path, actions_count))
}

/// Counts the entries of the manifest `actions` object.
fn count_manifest_actions(manifest_path: &Path, manifest: &Value) -> Result<usize> {
    match manifest.get("actions") {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Object(actions)) => Ok(actions.len()),
        Some(_) => Err(invalid_manifest(
            manifest_path,
            "`actions` must be a JSON object",
        )),
    }
}

/// Validates one legacy app entry and converts it into a registry entry.
fn legacy_app_entry(id: &str, raw_path: &Value, legacy_file: &Path) -> Result<RepoEntry> {
    if !is_safe_repo_id(id) {
        return Err(EucliRunError::InvalidRepoId(id.to_string()));
    }
    let raw_path = raw_path.as_str().ok_or_else(|| {
        invalid_registry(
            legacy_file,
            format!("legacy app `{id}` must map to a string path"),
        )
    })?;

    let repo_dir = Path::new(raw_path);
    if !repo_dir.is_absolute() {
        return Err(EucliRunError::PathNotAbsolute(raw_path.to_string()));
    }
    if !repo_dir.is_dir() {
        return Err(EucliRunError::RepoDirNotFound(raw_path.to_string()));
    }

    let normalized = normalize_lexical(repo_dir);
    verify_repo_manifest_exists(&normalized, None)?;
    Ok(RepoEntry {
        path: path_to_string(&normalized),
        manifest: None,
    })
}

/// Verifies that a repository exposes a readable manifest that is a JSON object.
fn verify_repo_manifest_exists(
    repo_root: &Path,
    explicit_manifest: Option<&str>,
) -> Result<PathBuf> {
    let manifest_path = locate_manifest_path(repo_root, explicit_manifest)?;
    read_manifest_object(&manifest_path)?;
    Ok(manifest_path)
}

/// Locates a manifest file following the explicit override and candidate order.
fn locate_manifest_path(repo_root: &Path, explicit_manifest: Option<&str>) -> Result<PathBuf> {
    if let Some(raw) = explicit_manifest {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(EucliRunError::ManifestNotFound(
                repo_root.display().to_string(),
            ));
        }

        let candidate = Path::new(trimmed);
        let resolved = if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            repo_root.join(candidate)
        };
        let resolved = normalize_lexical(&resolved);
        return if resolved.is_file() {
            Ok(resolved)
        } else {
            Err(EucliRunError::ManifestNotFound(
                repo_root.display().to_string(),
            ))
        };
    }

    for relative in CANDIDATE_MANIFESTS {
        let candidate = normalize_lexical(&repo_root.join(relative));
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(EucliRunError::ManifestNotFound(
        repo_root.display().to_string(),
    ))
}

/// Reads a manifest file and asserts that its top-level JSON value is an object.
fn read_manifest_object(manifest_path: &Path) -> Result<Value> {
    let text = read_text(manifest_path, "action manifest")?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| invalid_manifest(manifest_path, format!("invalid JSON: {error}")))?;
    if !value.is_object() {
        return Err(invalid_manifest(
            manifest_path,
            "top-level JSON value must be an object",
        ));
    }
    Ok(value)
}

/// Collapses `.` and lexical `..` components without touching the filesystem.
///
/// Unlike `Path::canonicalize`, this never introduces Windows `\\?\` verbatim
/// prefixes, so paths stay portable and human-readable.
fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(
                    normalized.components().next_back(),
                    Some(Component::Normal(_))
                ) {
                    normalized.pop();
                } else if !normalized.has_root() {
                    normalized.push("..");
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

/// Reads a UTF-8 text file, attaching the caller's context on failure.
fn read_text(path: &Path, what: &str) -> Result<String> {
    std::fs::read_to_string(path).map_err(|source| EucliRunError::Io {
        context: format!("reading {what} {}", path.display()),
        source,
    })
}

/// Renders a path as an owned string for on-disk storage.
fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Builds an `InvalidRegistry` error with the offending file path.
fn invalid_registry(path: &Path, message: impl Into<String>) -> EucliRunError {
    EucliRunError::InvalidRegistry {
        path: path.display().to_string(),
        message: message.into(),
    }
}

/// Builds an `InvalidManifest` error with the offending file path.
fn invalid_manifest(path: &Path, message: impl Into<String>) -> EucliRunError {
    EucliRunError::InvalidManifest {
        path: path.display().to_string(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use tempfile::TempDir;

    const EMPTY_MANIFEST: &str = r#"{"actions":{}}"#;

    fn temp_dir() -> TempDir {
        tempfile::tempdir().expect("create temp dir")
    }

    fn registry_path(dir: &TempDir) -> PathBuf {
        dir.path().join("registry.json")
    }

    fn make_repo(dir: &TempDir, name: &str, manifest: &str) -> PathBuf {
        let repo = dir.path().join(name);
        fs::create_dir_all(&repo).expect("create repo dir");
        fs::write(repo.join("eucli-run.json"), manifest).expect("write manifest");
        repo
    }

    fn write_legacy_registry(dir: &TempDir, apps: Value) -> PathBuf {
        let path = dir.path().join("app-registry.json");
        let document = serde_json::json!({ "apps": apps });
        fs::write(
            &path,
            serde_json::to_string_pretty(&document).expect("serialize legacy registry"),
        )
        .expect("write legacy registry");
        path
    }

    #[test]
    fn accepts_safe_repo_ids() {
        for id in ["a", "ai-draw", "A1._-", "a.b.c", "_x", "0", "..hidden"] {
            assert!(is_safe_repo_id(id), "expected `{id}` to be safe");
        }
    }

    #[test]
    fn rejects_unsafe_repo_ids() {
        for id in [
            "",
            ".",
            "..",
            "a/b",
            "a\\b",
            "a b",
            "a\tb",
            "ai-draw!",
            "naive\u{ef}",
            "a\0b",
        ] {
            assert!(!is_safe_repo_id(id), "expected `{id:?}` to be unsafe");
        }
    }

    #[test]
    fn explicit_registry_path_takes_priority() {
        let explicit = PathBuf::from("custom").join("registry.json");
        assert_eq!(
            resolve_registry_path(Some(explicit.as_path())).expect("resolve path"),
            explicit
        );
    }

    #[test]
    fn missing_registry_file_loads_as_empty_v1() {
        let dir = temp_dir();
        let registry = load_registry(&dir.path().join("absent.json")).expect("load registry");

        assert_eq!(registry.version, REGISTRY_VERSION);
        assert!(registry.repos.is_empty());
    }

    #[test]
    fn loads_valid_registry_file() {
        let dir = temp_dir();
        let repo = dir.path().join("repo");
        let path = dir.path().join("registry.json");
        let document = serde_json::json!({
            "version": 1,
            "repos": {
                "ai-draw": { "path": path_to_string(&repo), "manifest": "custom.json" }
            }
        });
        fs::write(
            &path,
            serde_json::to_string_pretty(&document).expect("serialize registry"),
        )
        .expect("write registry");

        let registry = load_registry(&path).expect("load registry");
        assert_eq!(registry.version, REGISTRY_VERSION);
        assert_eq!(registry.repos["ai-draw"].path, path_to_string(&repo));
        assert_eq!(
            registry.repos["ai-draw"].manifest.as_deref(),
            Some("custom.json")
        );
    }

    #[test]
    fn rejects_registry_with_unsupported_version() {
        let dir = temp_dir();
        let path = dir.path().join("registry.json");
        let document = serde_json::json!({ "version": 2, "repos": {} });
        fs::write(&path, serde_json::to_string(&document).expect("serialize")).expect("write");

        let error = load_registry(&path).expect_err("version rejected");
        assert!(matches!(error, EucliRunError::InvalidRegistry { .. }));
    }

    #[test]
    fn rejects_registry_with_relative_repo_path() {
        let dir = temp_dir();
        let path = dir.path().join("registry.json");
        let document = serde_json::json!({
            "version": 1,
            "repos": { "demo": { "path": "relative/repo", "manifest": null } }
        });
        fs::write(&path, serde_json::to_string(&document).expect("serialize")).expect("write");

        let error = load_registry(&path).expect_err("relative path rejected");
        assert!(matches!(error, EucliRunError::InvalidRegistry { .. }));
    }

    #[test]
    fn rejects_registry_with_unsafe_repo_id() {
        let dir = temp_dir();
        let path = dir.path().join("registry.json");
        let repo = dir.path().join("repo");
        let document = serde_json::json!({
            "version": 1,
            "repos": { "../escape": { "path": path_to_string(&repo), "manifest": null } }
        });
        fs::write(&path, serde_json::to_string(&document).expect("serialize")).expect("write");

        let error = load_registry(&path).expect_err("unsafe id rejected");
        assert!(matches!(error, EucliRunError::InvalidRegistry { .. }));
    }

    #[test]
    fn rejects_registry_with_invalid_json() {
        let dir = temp_dir();
        let path = dir.path().join("registry.json");
        fs::write(&path, "{ not json").expect("write registry");

        let error = load_registry(&path).expect_err("invalid JSON rejected");
        assert!(matches!(error, EucliRunError::InvalidRegistry { .. }));
    }

    #[test]
    fn save_registry_writes_pretty_json_with_trailing_newline() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let mut repos = BTreeMap::new();
        repos.insert(
            "zeta".to_string(),
            RepoEntry {
                path: path_to_string(&dir.path().join("zeta")),
                manifest: None,
            },
        );
        repos.insert(
            "alpha".to_string(),
            RepoEntry {
                path: path_to_string(&dir.path().join("alpha")),
                manifest: Some("custom.json".to_string()),
            },
        );
        let registry = RegistryFile {
            version: REGISTRY_VERSION,
            repos,
        };

        save_registry(&path, &registry).expect("save registry");
        let text = fs::read_to_string(&path).expect("read registry");

        assert!(text.ends_with('\n'));
        assert!(text.contains("\n  \"repos\""));
        assert!(
            text.find("\"alpha\"").expect("alpha present")
                < text.find("\"zeta\"").expect("zeta present")
        );
        let decoded: RegistryFile = serde_json::from_str(&text).expect("deserialize registry");
        assert_eq!(decoded, registry);
    }

    #[test]
    fn register_creates_parent_directories_and_writes_sorted_registry() {
        let dir = temp_dir();
        let path = dir
            .path()
            .join("nested")
            .join("state")
            .join("registry.json");
        let zeta = make_repo(&dir, "zeta", EMPTY_MANIFEST);
        let alpha = make_repo(
            &dir,
            "alpha",
            r#"{"actions":{"build":"echo build","test":{"command":"echo test"}}}"#,
        );

        register_repo(&path, "zeta", &zeta, None).expect("register zeta");
        register_repo(&path, "alpha", &alpha, None).expect("register alpha");

        let text = fs::read_to_string(&path).expect("read registry");
        assert!(text.ends_with('\n'));
        assert!(
            text.find("\"alpha\"").expect("alpha present")
                < text.find("\"zeta\"").expect("zeta present")
        );
        let decoded: RegistryFile = serde_json::from_str(&text).expect("deserialize registry");
        assert_eq!(decoded.version, REGISTRY_VERSION);
        assert_eq!(decoded.repos.len(), 2);
        assert_eq!(decoded.repos["alpha"].path, path_to_string(&alpha));
        assert_eq!(decoded.repos["zeta"].path, path_to_string(&zeta));
    }

    #[test]
    fn register_rejects_unsafe_id_without_writing() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let repo = make_repo(&dir, "repo", EMPTY_MANIFEST);

        let error = register_repo(&path, "../escape", &repo, None).expect_err("unsafe id rejected");
        assert!(matches!(error, EucliRunError::InvalidRepoId(id) if id == "../escape"));
        assert!(!path.exists());
    }

    #[test]
    fn register_rejects_relative_path_without_writing() {
        let dir = temp_dir();
        let path = registry_path(&dir);

        let error = register_repo(&path, "demo", Path::new("relative/repo"), None)
            .expect_err("relative path rejected");
        assert!(matches!(error, EucliRunError::PathNotAbsolute(_)));
        assert!(!path.exists());
    }

    #[test]
    fn register_rejects_missing_directory_without_writing() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let missing = dir.path().join("missing");

        let error = register_repo(&path, "demo", &missing, None).expect_err("missing dir rejected");
        assert!(matches!(error, EucliRunError::RepoDirNotFound(_)));
        assert!(!path.exists());
    }

    #[test]
    fn register_rejects_missing_manifest_without_writing() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let repo = dir.path().join("bare");
        fs::create_dir_all(&repo).expect("create repo dir");

        let error =
            register_repo(&path, "demo", &repo, None).expect_err("missing manifest rejected");
        assert!(matches!(error, EucliRunError::ManifestNotFound(_)));
        assert!(!path.exists());
    }

    #[test]
    fn register_rejects_manifest_that_is_not_a_json_object() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let repo = make_repo(&dir, "bad-manifest", "[]");

        let error =
            register_repo(&path, "demo", &repo, None).expect_err("invalid manifest rejected");
        assert!(matches!(error, EucliRunError::InvalidManifest { .. }));
        assert!(!path.exists());
    }

    #[test]
    fn register_updates_existing_entry_and_reports_previous_path() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let first = make_repo(&dir, "first", EMPTY_MANIFEST);
        let second = make_repo(&dir, "second", EMPTY_MANIFEST);

        let created = register_repo(&path, "demo", &first, None).expect("register first");
        assert_eq!(created.previous_path, None);

        let updated = register_repo(&path, "demo", &second, None).expect("register second");
        assert_eq!(updated.previous_path, Some(path_to_string(&first)));
        assert_eq!(updated.path, second);

        let saved = load_registry(&path).expect("load registry");
        assert_eq!(saved.repos["demo"].path, path_to_string(&second));
    }

    #[test]
    fn register_honours_explicit_manifest_override() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let repo = make_repo(&dir, "repo", EMPTY_MANIFEST);
        fs::write(repo.join("custom.json"), EMPTY_MANIFEST).expect("write custom manifest");

        let outcome = register_repo(&path, "demo", &repo, Some("custom.json")).expect("register");
        assert_eq!(outcome.manifest.as_deref(), Some("custom.json"));

        let resolved = resolve_repo(&path, "demo").expect("resolve repo");
        assert_eq!(resolved.manifest_path, repo.join("custom.json"));
    }

    #[test]
    fn unregister_removes_entry_and_returns_it() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let repo = make_repo(&dir, "repo", EMPTY_MANIFEST);
        register_repo(&path, "demo", &repo, None).expect("register");

        let removed = unregister_repo(&path, "demo").expect("unregister");
        assert_eq!(removed.path, path_to_string(&repo));
        assert!(load_registry(&path)
            .expect("load registry")
            .repos
            .is_empty());
    }

    #[test]
    fn unregister_errors_for_unknown_id_without_writing() {
        let dir = temp_dir();
        let path = registry_path(&dir);

        let error = unregister_repo(&path, "missing").expect_err("unknown id rejected");
        assert!(matches!(error, EucliRunError::RepoNotRegistered(id) if id == "missing"));
        assert!(!path.exists());
    }

    #[test]
    fn resolve_repo_returns_root_and_manifest_paths() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let repo = make_repo(&dir, "repo", EMPTY_MANIFEST);
        register_repo(&path, "demo", &repo, None).expect("register");

        let resolved = resolve_repo(&path, "demo").expect("resolve repo");
        assert_eq!(resolved.id, "demo");
        assert_eq!(resolved.root_dir, repo);
        assert_eq!(resolved.manifest_path, repo.join("eucli-run.json"));
    }

    #[test]
    fn resolve_repo_discovers_nested_manifest_in_priority_order() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let repo = dir.path().join("repo");
        fs::create_dir_all(repo.join(".eucli-run")).expect("create protocol dir");
        fs::write(repo.join(".eucli-run").join("actions.json"), EMPTY_MANIFEST)
            .expect("write nested manifest");
        register_repo(&path, "demo", &repo, None).expect("register");

        let resolved = resolve_repo(&path, "demo").expect("resolve repo");
        assert_eq!(
            resolved.manifest_path,
            repo.join(".eucli-run").join("actions.json")
        );
    }

    #[test]
    fn resolve_repo_errors_for_unregistered_id() {
        let dir = temp_dir();
        let path = registry_path(&dir);

        let error = resolve_repo(&path, "missing").expect_err("unregistered id rejected");
        assert!(matches!(error, EucliRunError::RepoNotRegistered(id) if id == "missing"));
    }

    #[test]
    fn resolve_repo_errors_when_directory_disappears() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let repo = make_repo(&dir, "repo", EMPTY_MANIFEST);
        register_repo(&path, "demo", &repo, None).expect("register");
        fs::remove_dir_all(&repo).expect("remove repo dir");

        let error = resolve_repo(&path, "demo").expect_err("missing dir rejected");
        assert!(matches!(error, EucliRunError::RepoDirNotFound(_)));
    }

    #[test]
    fn resolve_repo_errors_when_manifest_disappears() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let repo = make_repo(&dir, "repo", EMPTY_MANIFEST);
        register_repo(&path, "demo", &repo, None).expect("register");
        fs::remove_file(repo.join("eucli-run.json")).expect("remove manifest");

        let error = resolve_repo(&path, "demo").expect_err("missing manifest rejected");
        assert!(matches!(error, EucliRunError::ManifestNotFound(_)));
    }

    #[test]
    fn inspect_all_repos_reports_ok_and_broken_entries_in_sorted_order() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let zeta = make_repo(&dir, "zeta", EMPTY_MANIFEST);
        let alpha = make_repo(
            &dir,
            "alpha",
            r#"{"actions":{"build":"echo build","test":{"command":"echo test"}}}"#,
        );
        let broken = dir.path().join("broken");

        let mut repos = BTreeMap::new();
        repos.insert(
            "zeta".to_string(),
            RepoEntry {
                path: path_to_string(&zeta),
                manifest: None,
            },
        );
        repos.insert(
            "broken".to_string(),
            RepoEntry {
                path: path_to_string(&broken),
                manifest: None,
            },
        );
        repos.insert(
            "alpha".to_string(),
            RepoEntry {
                path: path_to_string(&alpha),
                manifest: None,
            },
        );
        save_registry(
            &path,
            &RegistryFile {
                version: REGISTRY_VERSION,
                repos,
            },
        )
        .expect("save registry");

        let inspections = inspect_all_repos(&path).expect("inspect registry");
        let ids: Vec<&str> = inspections.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["alpha", "broken", "zeta"]);

        let alpha = &inspections[0];
        assert!(alpha.ok);
        assert_eq!(alpha.actions_count, 2);
        assert_eq!(alpha.error, None);
        assert!(alpha
            .manifest
            .as_deref()
            .expect("manifest path")
            .ends_with("eucli-run.json"));

        let broken = &inspections[1];
        assert!(!broken.ok);
        assert_eq!(broken.actions_count, 0);
        assert!(broken.manifest.is_none());
        assert!(broken.error.is_some());

        let zeta = &inspections[2];
        assert!(zeta.ok);
        assert_eq!(zeta.actions_count, 0);
        assert_eq!(zeta.error, None);
    }

    #[test]
    fn inspect_all_repos_flags_non_object_actions() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let repo = make_repo(&dir, "repo", r#"{"actions":[]}"#);

        let mut repos = BTreeMap::new();
        repos.insert(
            "demo".to_string(),
            RepoEntry {
                path: path_to_string(&repo),
                manifest: None,
            },
        );
        save_registry(
            &path,
            &RegistryFile {
                version: REGISTRY_VERSION,
                repos,
            },
        )
        .expect("save registry");

        let inspections = inspect_all_repos(&path).expect("inspect registry");
        assert_eq!(inspections.len(), 1);
        assert!(!inspections[0].ok);
        assert!(inspections[0]
            .error
            .as_deref()
            .expect("error message")
            .contains("actions"));
    }

    #[test]
    fn inspect_all_repos_on_missing_registry_is_empty() {
        let dir = temp_dir();
        let inspections =
            inspect_all_repos(&dir.path().join("absent.json")).expect("inspect registry");
        assert!(inspections.is_empty());
    }

    #[test]
    fn import_legacy_non_strict_imports_valid_and_skips_broken() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let valid = make_repo(&dir, "valid", EMPTY_MANIFEST);
        let missing = dir.path().join("missing");
        let legacy = write_legacy_registry(
            &dir,
            serde_json::json!({
                "valid-repo": path_to_string(&valid),
                "missing-repo": path_to_string(&missing),
                "bad id": path_to_string(&valid),
                "relative-repo": "relative/path",
                "numeric-repo": 7
            }),
        );

        let summary = import_legacy_registry(&path, &legacy, false).expect("import legacy");
        assert_eq!(summary.imported, ["valid-repo".to_string()]);
        let skipped_ids: Vec<&str> = summary.skipped.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(
            skipped_ids,
            ["bad id", "missing-repo", "numeric-repo", "relative-repo"]
        );
        assert!(summary
            .skipped
            .iter()
            .all(|(_, message)| !message.is_empty()));

        let saved = load_registry(&path).expect("load registry");
        assert_eq!(saved.repos.len(), 1);
        assert_eq!(saved.repos["valid-repo"].path, path_to_string(&valid));
        assert_eq!(saved.repos["valid-repo"].manifest, None);
    }

    #[test]
    fn import_legacy_strict_aborts_without_writing() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let valid = make_repo(&dir, "valid", EMPTY_MANIFEST);
        let missing = dir.path().join("missing");
        let legacy = write_legacy_registry(
            &dir,
            serde_json::json!({
                "aaa-valid": path_to_string(&valid),
                "zzz-missing": path_to_string(&missing)
            }),
        );

        let error = import_legacy_registry(&path, &legacy, true).expect_err("strict import fails");
        assert!(matches!(error, EucliRunError::RepoDirNotFound(_)));
        assert!(!path.exists());
    }

    #[test]
    fn import_legacy_strict_imports_when_all_entries_are_valid() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let valid = make_repo(&dir, "valid", EMPTY_MANIFEST);
        let legacy = write_legacy_registry(
            &dir,
            serde_json::json!({ "valid-repo": path_to_string(&valid) }),
        );

        let summary = import_legacy_registry(&path, &legacy, true).expect("strict import");
        assert_eq!(summary.imported, ["valid-repo".to_string()]);
        assert!(summary.skipped.is_empty());
        assert!(path.exists());
    }

    #[test]
    fn import_legacy_rejects_documents_without_apps_object() {
        let dir = temp_dir();
        let path = registry_path(&dir);
        let legacy = dir.path().join("app-registry.json");

        for document in [
            serde_json::json!({}),
            serde_json::json!({ "apps": [] }),
            serde_json::json!([]),
        ] {
            fs::write(
                &legacy,
                serde_json::to_string(&document).expect("serialize legacy"),
            )
            .expect("write legacy");
            let error =
                import_legacy_registry(&path, &legacy, false).expect_err("malformed legacy");
            assert!(matches!(error, EucliRunError::InvalidRegistry { .. }));
            assert!(!path.exists());
        }
    }
}
