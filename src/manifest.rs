//! Action manifest discovery and parsing.

use std::path::{Path, PathBuf};

use crate::error::Result;
use crate::types::LoadedManifest;

/// Manifest file locations probed inside a repository root, in priority order.
pub const CANDIDATE_MANIFESTS: &[&str] = &[
    "eucli-run.json",
    ".eucli-run/actions.json",
    ".fast-window-dev-protocol/fast-window-dev-protocol.json",
];

/// Locates the action manifest for a repository, honouring an explicit override.
#[allow(unused_variables)]
pub fn discover_manifest(repo_root: &Path, explicit_manifest: Option<&str>) -> Result<PathBuf> {
    todo!()
}

/// Parses a manifest file into resolved action definitions.
#[allow(unused_variables)]
pub fn load_manifest(manifest_path: &Path) -> Result<LoadedManifest> {
    todo!()
}
