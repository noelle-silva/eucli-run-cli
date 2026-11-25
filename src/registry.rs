//! Repository registration, registry persistence, and repository lookup.

use std::path::{Path, PathBuf};

use crate::error::Result;
use crate::types::{
    ImportSummary, RegisterOutcome, RegistryFile, RepoEntry, RepoInspection, ResolvedRepo,
};

/// Returns `true` when `id` is safe to use as a registry key.
#[allow(unused_variables)]
pub fn is_safe_repo_id(id: &str) -> bool {
    todo!()
}

/// Resolves the active registry file path from flags, environment, and platform defaults.
#[allow(unused_variables)]
pub fn resolve_registry_path(explicit: Option<&Path>) -> Result<PathBuf> {
    todo!()
}

/// Loads the registry file, returning an empty v1 registry when it does not exist.
#[allow(unused_variables)]
pub fn load_registry(registry_path: &Path) -> Result<RegistryFile> {
    todo!()
}

/// Persists the registry file as pretty JSON with a trailing newline.
#[allow(unused_variables)]
pub fn save_registry(registry_path: &Path, registry: &RegistryFile) -> Result<()> {
    todo!()
}

/// Validates and registers a repository, returning what changed.
#[allow(unused_variables)]
pub fn register_repo(
    registry_path: &Path,
    id: &str,
    repo_dir: &Path,
    manifest: Option<&str>,
) -> Result<RegisterOutcome> {
    todo!()
}

/// Removes a repository from the registry and returns its previous entry.
#[allow(unused_variables)]
pub fn unregister_repo(registry_path: &Path, id: &str) -> Result<RepoEntry> {
    todo!()
}

/// Resolves a registered repository to its root directory and manifest path.
#[allow(unused_variables)]
pub fn resolve_repo(registry_path: &Path, id: &str) -> Result<ResolvedRepo> {
    todo!()
}

/// Inspects every registered repository without short-circuiting on failures.
#[allow(unused_variables)]
pub fn inspect_all_repos(registry_path: &Path) -> Result<Vec<RepoInspection>> {
    todo!()
}

/// Imports a legacy `app-registry.json` into the current registry.
#[allow(unused_variables)]
pub fn import_legacy_registry(
    registry_path: &Path,
    legacy_file: &Path,
    strict: bool,
) -> Result<ImportSummary> {
    todo!()
}
