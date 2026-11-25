//! Action manifest discovery and parsing.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value};

use crate::error::{EucliRunError, Result};
use crate::types::{ActionDef, LoadedManifest};

/// Manifest file locations probed inside a repository root, in priority order.
pub const CANDIDATE_MANIFESTS: &[&str] = &[
    "eucli-run.json",
    ".eucli-run/actions.json",
    ".fast-window-dev-protocol/fast-window-dev-protocol.json",
];

/// Locates the action manifest for a repository, honouring an explicit override.
pub fn discover_manifest(repo_root: &Path, explicit_manifest: Option<&str>) -> Result<PathBuf> {
    if !repo_root.is_dir() {
        return Err(EucliRunError::RepoDirNotFound(
            repo_root.display().to_string(),
        ));
    }

    if let Some(raw) = explicit_manifest {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(EucliRunError::ManifestNotFound(
                repo_root.display().to_string(),
            ));
        }
        let candidate = resolve_against(repo_root, Path::new(trimmed));
        if candidate.is_file() {
            return Ok(normalize_lexical(&candidate));
        }
        return Err(EucliRunError::ManifestNotFound(
            candidate.display().to_string(),
        ));
    }

    for relative in CANDIDATE_MANIFESTS {
        let candidate = repo_root.join(relative);
        if candidate.is_file() {
            return Ok(normalize_lexical(&candidate));
        }
    }

    Err(EucliRunError::ManifestNotFound(
        repo_root.display().to_string(),
    ))
}

/// Parses a manifest file into resolved action definitions.
pub fn load_manifest(manifest_path: &Path) -> Result<LoadedManifest> {
    let content = std::fs::read_to_string(manifest_path).map_err(|source| EucliRunError::Io {
        context: format!("read action manifest {}", manifest_path.display()),
        source,
    })?;
    let root: Value = serde_json::from_str(&content)
        .map_err(|error| invalid_manifest(manifest_path, format!("invalid JSON: {error}")))?;
    let root = root
        .as_object()
        .ok_or_else(|| invalid_manifest(manifest_path, "top-level value must be a JSON object"))?;

    let manifest_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let default_cwd = parse_default_cwd(root.get("cwd"), manifest_dir, manifest_path)?;
    let actions = parse_actions(
        root.get("actions"),
        manifest_dir,
        &default_cwd,
        manifest_path,
    )?;

    Ok(LoadedManifest {
        manifest_path: normalize_lexical(manifest_path),
        default_cwd,
        actions,
    })
}

/// Resolves the manifest-level `cwd`, defaulting to the manifest directory.
fn parse_default_cwd(
    raw: Option<&Value>,
    manifest_dir: &Path,
    manifest_path: &Path,
) -> Result<PathBuf> {
    match raw {
        None | Some(Value::Null) => Ok(normalize_lexical(manifest_dir)),
        Some(Value::String(value)) => Ok(normalize_lexical(&resolve_against(
            manifest_dir,
            Path::new(value),
        ))),
        Some(_) => Err(invalid_manifest(
            manifest_path,
            "top-level `cwd` must be a string",
        )),
    }
}

/// Parses the `actions` object into resolved action definitions.
fn parse_actions(
    raw: Option<&Value>,
    manifest_dir: &Path,
    default_cwd: &Path,
    manifest_path: &Path,
) -> Result<BTreeMap<String, ActionDef>> {
    let actions = match raw {
        None | Some(Value::Null) => return Ok(BTreeMap::new()),
        Some(Value::Object(actions)) => actions,
        Some(_) => {
            return Err(invalid_manifest(
                manifest_path,
                "`actions` must be a JSON object",
            ))
        }
    };

    let mut parsed = BTreeMap::new();
    for (name, definition) in actions {
        if name.trim().is_empty() {
            return Err(invalid_manifest(
                manifest_path,
                "action names must not be empty",
            ));
        }
        let action = parse_action(name, definition, manifest_dir, default_cwd, manifest_path)?;
        parsed.insert(name.clone(), action);
    }
    Ok(parsed)
}

/// Parses one action, accepting both shorthand strings and full objects.
fn parse_action(
    name: &str,
    raw: &Value,
    manifest_dir: &Path,
    default_cwd: &Path,
    manifest_path: &Path,
) -> Result<ActionDef> {
    match raw {
        Value::String(command) => Ok(ActionDef {
            command: command.clone(),
            cwd: default_cwd.to_path_buf(),
            env: BTreeMap::new(),
            artifact: BTreeMap::new(),
        }),
        Value::Object(definition) => {
            parse_action_object(name, definition, manifest_dir, default_cwd, manifest_path)
        }
        _ => Err(invalid_action(
            manifest_path,
            name,
            "must be a string or an object",
        )),
    }
}

/// Parses an object-form action; unknown keys (such as legacy `storePackage`) are ignored.
fn parse_action_object(
    name: &str,
    definition: &Map<String, Value>,
    manifest_dir: &Path,
    default_cwd: &Path,
    manifest_path: &Path,
) -> Result<ActionDef> {
    let command = match definition.get("command") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(command)) => command.clone(),
        Some(_) => {
            return Err(invalid_action(
                manifest_path,
                name,
                "`command` must be a string",
            ))
        }
    };

    let cwd = match definition.get("cwd") {
        None | Some(Value::Null) => default_cwd.to_path_buf(),
        Some(Value::String(value)) => {
            normalize_lexical(&resolve_against(manifest_dir, Path::new(value)))
        }
        Some(_) => {
            return Err(invalid_action(
                manifest_path,
                name,
                "`cwd` must be a string",
            ))
        }
    };

    let env = parse_env(name, definition.get("env"), manifest_path)?;
    let artifact = parse_artifact(name, definition.get("artifact"), manifest_path)?;

    Ok(ActionDef {
        command,
        cwd,
        env,
        artifact,
    })
}

/// Parses the `env` map, enforcing process-safe variable names.
fn parse_env(
    action: &str,
    raw: Option<&Value>,
    manifest_path: &Path,
) -> Result<BTreeMap<String, String>> {
    parse_string_map(
        action,
        "env",
        raw,
        manifest_path,
        |key| !key.is_empty() && !key.contains('=') && !key.contains('\0'),
        "must be non-empty and must not contain '=' or NUL",
    )
}

/// Parses the `artifact` map, mapping receipt fields to dotted result paths.
fn parse_artifact(
    action: &str,
    raw: Option<&Value>,
    manifest_path: &Path,
) -> Result<BTreeMap<String, String>> {
    parse_string_map(
        action,
        "artifact",
        raw,
        manifest_path,
        |key| !key.is_empty(),
        "must be non-empty",
    )
}

/// Parses a JSON object of string values, applying a per-key validity rule.
fn parse_string_map(
    action: &str,
    field: &str,
    raw: Option<&Value>,
    manifest_path: &Path,
    valid_key: impl Fn(&str) -> bool,
    key_requirement: &str,
) -> Result<BTreeMap<String, String>> {
    let values = match raw {
        None | Some(Value::Null) => return Ok(BTreeMap::new()),
        Some(Value::Object(values)) => values,
        Some(_) => {
            return Err(invalid_action(
                manifest_path,
                action,
                format!("`{field}` must be an object"),
            ))
        }
    };

    let mut parsed = BTreeMap::new();
    for (key, value) in values {
        if !valid_key(key) {
            return Err(invalid_action(
                manifest_path,
                action,
                format!("`{field}` key {key:?} {key_requirement}"),
            ));
        }
        let Value::String(value) = value else {
            return Err(invalid_action(
                manifest_path,
                action,
                format!("`{field}` value for key {key:?} must be a string"),
            ));
        };
        parsed.insert(key.clone(), value.clone());
    }
    Ok(parsed)
}

/// Joins `path` onto `base` unless it is already absolute.
fn resolve_against(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// Collapses `.` and `..` components lexically, without touching the filesystem
/// or introducing a Windows `\\?\` verbatim prefix.
fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(
                    normalized.components().next_back(),
                    Some(Component::Normal(_))
                ) {
                    normalized.pop();
                } else if !normalized.has_root() {
                    normalized.push(component.as_os_str());
                }
            }
        }
    }
    if normalized.as_os_str().is_empty() {
        normalized.push(".");
    }
    normalized
}

/// Builds an `InvalidManifest` error carrying the manifest path.
fn invalid_manifest(path: &Path, message: impl Into<String>) -> EucliRunError {
    EucliRunError::InvalidManifest {
        path: path.display().to_string(),
        message: message.into(),
    }
}

/// Builds an `InvalidManifest` error scoped to one action.
fn invalid_action(path: &Path, action: &str, message: impl std::fmt::Display) -> EucliRunError {
    invalid_manifest(path, format!("action `{action}`: {message}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_fixture(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create fixture parent directory");
        }
        std::fs::write(path, content).expect("write manifest fixture");
    }

    #[test]
    fn discovery_prefers_candidates_in_declared_order() {
        let repo = tempfile::tempdir().expect("temp repo");
        let root = repo.path();
        let primary = root.join("eucli-run.json");
        let secondary = root.join(".eucli-run/actions.json");
        let legacy = root.join(".fast-window-dev-protocol/fast-window-dev-protocol.json");
        write_fixture(&primary, "{}");
        write_fixture(&secondary, "{}");
        write_fixture(&legacy, "{}");

        assert_eq!(
            discover_manifest(root, None).expect("primary manifest"),
            normalize_lexical(&primary)
        );

        std::fs::remove_file(&primary).expect("remove primary manifest");
        assert_eq!(
            discover_manifest(root, None).expect("secondary manifest"),
            normalize_lexical(&secondary)
        );

        std::fs::remove_file(&secondary).expect("remove secondary manifest");
        assert_eq!(
            discover_manifest(root, None).expect("legacy manifest"),
            normalize_lexical(&legacy)
        );
    }

    #[test]
    fn explicit_manifest_override_beats_discovery() {
        let repo = tempfile::tempdir().expect("temp repo");
        let root = repo.path();
        write_fixture(&root.join("eucli-run.json"), "{}");
        let override_relative = root.join("custom/actions.json");
        write_fixture(&override_relative, "{}");

        assert_eq!(
            discover_manifest(root, Some("  custom/actions.json  ")).expect("relative override"),
            normalize_lexical(&override_relative)
        );

        let external = tempfile::tempdir().expect("external dir");
        let override_absolute = external.path().join("manifest.json");
        write_fixture(&override_absolute, "{}");
        assert_eq!(
            discover_manifest(root, Some(override_absolute.to_str().expect("utf-8 path")))
                .expect("absolute override"),
            normalize_lexical(&override_absolute)
        );
    }

    #[test]
    fn missing_manifest_is_reported() {
        let repo = tempfile::tempdir().expect("temp repo");
        let root = repo.path();

        assert!(matches!(
            discover_manifest(root, None).expect_err("no manifest"),
            EucliRunError::ManifestNotFound(_)
        ));
        assert!(matches!(
            discover_manifest(root, Some("missing.json")).expect_err("missing explicit manifest"),
            EucliRunError::ManifestNotFound(_)
        ));
        assert!(matches!(
            discover_manifest(root, Some("   ")).expect_err("empty explicit manifest"),
            EucliRunError::ManifestNotFound(_)
        ));

        let absent_root = root.join("does-not-exist");
        assert!(matches!(
            discover_manifest(&absent_root, None).expect_err("missing repo dir"),
            EucliRunError::RepoDirNotFound(_)
        ));
    }

    #[test]
    fn parses_legacy_fast_window_manifest() {
        let repo = tempfile::tempdir().expect("temp repo");
        let protocol_dir = repo.path().join(".fast-window-dev-protocol");
        let manifest_path = protocol_dir.join("fast-window-dev-protocol.json");
        write_fixture(
            &manifest_path,
            r#"{
                "$comment": "legacy protocol dictionary",
                "runner": "node",
                "actions": {
                    "helloworld": "echo helloworld",
                    "package": {
                        "command": "node ../scripts/package-app.mjs",
                        "storePackage": true,
                        "artifact": {
                            "path": "zipPath",
                            "name": "zipName",
                            "sha256": "sha256"
                        }
                    },
                    "exploded": {
                        "command": "node ../scripts/package-app.mjs",
                        "storePackage": { "form": "exploded", "outDir": "dist" }
                    }
                }
            }"#,
        );

        let loaded = load_manifest(&manifest_path).expect("legacy manifest loads");
        assert_eq!(loaded.manifest_path, normalize_lexical(&manifest_path));
        assert_eq!(loaded.default_cwd, normalize_lexical(&protocol_dir));
        assert_eq!(loaded.actions.len(), 3);

        let helloworld = &loaded.actions["helloworld"];
        assert_eq!(helloworld.command, "echo helloworld");
        assert_eq!(helloworld.cwd, normalize_lexical(&protocol_dir));
        assert!(helloworld.env.is_empty());
        assert!(helloworld.artifact.is_empty());

        let package = &loaded.actions["package"];
        assert_eq!(package.command, "node ../scripts/package-app.mjs");
        assert_eq!(package.cwd, normalize_lexical(&protocol_dir));
        assert_eq!(package.artifact["path"], "zipPath");
        assert_eq!(package.artifact["name"], "zipName");
        assert_eq!(package.artifact["sha256"], "sha256");

        let exploded = &loaded.actions["exploded"];
        assert_eq!(exploded.command, "node ../scripts/package-app.mjs");
        assert!(exploded.artifact.is_empty());
    }

    #[test]
    fn resolves_top_level_cwd_action_cwd_and_env() {
        let repo = tempfile::tempdir().expect("temp repo");
        let manifest_path = repo.path().join("eucli-run.json");
        let external_cwd = repo.path().join("external");
        let manifest = serde_json::json!({
            "cwd": "workspace",
            "actions": {
                "build": {
                    "command": "npm run build",
                    "env": { "NODE_ENV": "production", "MODE": "fast" }
                },
                "package": {
                    "command": "node pack.mjs",
                    "cwd": "dist",
                    "env": {}
                },
                "external": {
                    "command": "echo external",
                    "cwd": external_cwd.to_string_lossy()
                }
            }
        });
        write_fixture(
            &manifest_path,
            &serde_json::to_string_pretty(&manifest).expect("serialize fixture"),
        );

        let loaded = load_manifest(&manifest_path).expect("manifest loads");
        let workspace = normalize_lexical(&repo.path().join("workspace"));

        assert_eq!(loaded.default_cwd, workspace);
        assert_eq!(loaded.actions["build"].command, "npm run build");
        assert_eq!(loaded.actions["build"].cwd, workspace);
        assert_eq!(loaded.actions["build"].env["NODE_ENV"], "production");
        assert_eq!(loaded.actions["build"].env["MODE"], "fast");
        assert_eq!(
            loaded.actions["package"].cwd,
            normalize_lexical(&repo.path().join("dist"))
        );
        assert_eq!(
            loaded.actions["external"].cwd,
            normalize_lexical(&external_cwd)
        );
    }

    #[test]
    fn null_cwd_and_missing_actions_use_defaults() {
        let repo = tempfile::tempdir().expect("temp repo");
        let manifest_path = repo.path().join("eucli-run.json");
        write_fixture(&manifest_path, r#"{"cwd": null, "actions": null}"#);

        let loaded = load_manifest(&manifest_path).expect("manifest loads");
        assert_eq!(loaded.default_cwd, normalize_lexical(repo.path()));
        assert!(loaded.actions.is_empty());
    }

    #[test]
    fn object_action_defaults_to_empty_command_and_manifest_cwd() {
        let repo = tempfile::tempdir().expect("temp repo");
        let manifest_path = repo.path().join("eucli-run.json");
        write_fixture(&manifest_path, r#"{"actions": {"noop": {}}}"#);

        let loaded = load_manifest(&manifest_path).expect("manifest loads");
        let noop = &loaded.actions["noop"];
        assert_eq!(noop.command, "");
        assert_eq!(noop.cwd, normalize_lexical(repo.path()));
        assert!(noop.env.is_empty());
        assert!(noop.artifact.is_empty());
    }

    #[test]
    fn invalid_manifest_forms_are_rejected() {
        let cases = [
            ("null root", "null"),
            ("array root", "[]"),
            ("string root", "\"nope\""),
            ("non-object actions", r#"{"actions": []}"#),
            ("null action", r#"{"actions": {"a": null}}"#),
            ("array action", r#"{"actions": {"a": []}}"#),
            ("number action", r#"{"actions": {"a": 1}}"#),
            ("empty action name", r#"{"actions": {"": "echo"}}"#),
            ("blank action name", r#"{"actions": {"   ": "echo"}}"#),
            ("non-string top-level cwd", r#"{"cwd": 1}"#),
            (
                "non-string command",
                r#"{"actions": {"a": {"command": 1}}}"#,
            ),
            ("non-string action cwd", r#"{"actions": {"a": {"cwd": 1}}}"#),
            ("non-object env", r#"{"actions": {"a": {"env": []}}}"#),
            (
                "non-string env value",
                r#"{"actions": {"a": {"env": {"KEY": 1}}}}"#,
            ),
            (
                "env key with equals",
                r#"{"actions": {"a": {"env": {"BAD=KEY": "v"}}}}"#,
            ),
            (
                "env key with NUL",
                r#"{"actions": {"a": {"env": {"A\u0000B": "v"}}}}"#,
            ),
            ("empty env key", r#"{"actions": {"a": {"env": {"": "v"}}}}"#),
            (
                "non-object artifact",
                r#"{"actions": {"a": {"artifact": []}}}"#,
            ),
            (
                "non-string artifact value",
                r#"{"actions": {"a": {"artifact": {"path": 1}}}}"#,
            ),
            (
                "empty artifact key",
                r#"{"actions": {"a": {"artifact": {"": "x"}}}}"#,
            ),
            ("malformed JSON", "{ not json"),
        ];

        for (name, json) in cases {
            let dir = tempfile::tempdir().expect("temp dir");
            let path = dir.path().join("eucli-run.json");
            std::fs::write(&path, json).expect("write manifest fixture");
            let error = load_manifest(&path).expect_err(name);
            assert!(
                matches!(error, EucliRunError::InvalidManifest { .. }),
                "{name}: expected InvalidManifest, got: {error}"
            );
        }
    }

    #[test]
    fn normalize_lexical_collapses_dot_and_parent_components() {
        assert_eq!(
            normalize_lexical(Path::new("a/./b/../c")),
            PathBuf::from("a/c")
        );
        assert_eq!(normalize_lexical(Path::new("./a")), PathBuf::from("a"));
        assert_eq!(
            normalize_lexical(Path::new("a/b/../..")),
            PathBuf::from(".")
        );
        assert_eq!(normalize_lexical(Path::new("a/../..")), PathBuf::from(".."));
        assert_eq!(normalize_lexical(Path::new(".")), PathBuf::from("."));
    }

    #[test]
    fn normalize_lexical_clamps_parent_at_root_without_verbatim_prefix() {
        let root_relative = Path::new(std::path::MAIN_SEPARATOR_STR);
        let nested = root_relative.join("a").join("..").join("..").join("b");
        assert_eq!(
            normalize_lexical(&nested),
            normalize_lexical(&root_relative.join("b"))
        );

        let temp = tempfile::tempdir().expect("temp dir");
        let normalized = normalize_lexical(&temp.path().join("a").join("..").join("b"));
        assert_eq!(normalized, normalize_lexical(&temp.path().join("b")));
        #[cfg(windows)]
        assert!(!normalized.to_string_lossy().starts_with(r"\\?\"));
    }
}
