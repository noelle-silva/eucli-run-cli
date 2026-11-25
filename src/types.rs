//! Shared data structures used across the registry, manifest, executor, and CLI layers.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Schema version written to every `registry.json`.
pub const REGISTRY_VERSION: u32 = 1;

/// Version of the receipt contract emitted by `eucli-run`.
pub const RECEIPT_CONTRACT_VERSION: u32 = 1;

/// Default prefix prepended to receipt lines emitted on stdout.
pub const DEFAULT_RECEIPT_PREFIX: &str = "EUCLI-RUN-RECEIPT: ";

/// On-disk representation of the repository registry (`registry.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryFile {
    pub version: u32,
    pub repos: BTreeMap<String, RepoEntry>,
}

/// One registered repository entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoEntry {
    pub path: String,
    #[serde(default)]
    pub manifest: Option<String>,
}

/// Result of a successful `register` operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegisterOutcome {
    pub id: String,
    pub path: PathBuf,
    pub manifest: Option<String>,
    pub previous_path: Option<String>,
}

/// Fully resolved repository identity used by commands that operate on a repo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRepo {
    pub id: String,
    pub root_dir: PathBuf,
    pub manifest_path: PathBuf,
}

/// Per-repository health snapshot produced by `list`.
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

/// Summary of a legacy registry import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub imported: Vec<String>,
    pub skipped: Vec<(String, String)>,
}

/// One executable action parsed from a repository manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionDef {
    pub command: String,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub artifact: BTreeMap<String, String>,
}

/// Parsed action manifest with resolved working directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedManifest {
    pub manifest_path: PathBuf,
    pub default_cwd: PathBuf,
    pub actions: BTreeMap<String, ActionDef>,
}

/// Payload carried inside a receipt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReceiptData {
    pub result: serde_json::Value,
    pub artifact: BTreeMap<String, String>,
}

/// Machine-readable result of a single action execution.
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

/// Options controlling how an action is executed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOptions {
    pub stream_stdout: bool,
    pub stream_stderr: bool,
    pub extra_args: Vec<String>,
}

/// Outcome of executing an action, including raw output framing details.
#[derive(Debug, Clone, PartialEq)]
pub struct ExecResult {
    pub receipt: Receipt,
    pub raw_stdout_ended_with_newline: bool,
    pub raw_stdout_was_empty: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_file_round_trips_with_deterministic_ordering() {
        let mut repos = BTreeMap::new();
        repos.insert(
            "zeta".to_string(),
            RepoEntry {
                path: "C:\\zeta".to_string(),
                manifest: None,
            },
        );
        repos.insert(
            "alpha".to_string(),
            RepoEntry {
                path: "/alpha".to_string(),
                manifest: Some("eucli-run.json".to_string()),
            },
        );
        let registry = RegistryFile {
            version: REGISTRY_VERSION,
            repos,
        };

        let json = serde_json::to_string(&registry).expect("registry serializes");
        assert_eq!(
            json,
            r#"{"version":1,"repos":{"alpha":{"path":"/alpha","manifest":"eucli-run.json"},"zeta":{"path":"C:\\zeta","manifest":null}}}"#
        );

        let decoded: RegistryFile = serde_json::from_str(&json).expect("registry deserializes");
        assert_eq!(decoded, registry);
    }

    #[test]
    fn receipt_uses_camel_case_contract_keys() {
        let mut artifact = BTreeMap::new();
        artifact.insert("name".to_string(), "app.zip".to_string());
        let receipt = Receipt {
            contract_version: RECEIPT_CONTRACT_VERSION,
            repo: "ai-draw".to_string(),
            action: "package".to_string(),
            status: "succeeded".to_string(),
            exit_code: Some(0),
            error: String::new(),
            data: ReceiptData {
                result: serde_json::json!({ "zipName": "app.zip" }),
                artifact,
            },
        };

        let value = serde_json::to_value(&receipt).expect("receipt serializes");
        assert_eq!(
            value,
            serde_json::json!({
                "contractVersion": 1,
                "repo": "ai-draw",
                "action": "package",
                "status": "succeeded",
                "exitCode": 0,
                "error": "",
                "data": {
                    "result": { "zipName": "app.zip" },
                    "artifact": { "name": "app.zip" }
                }
            })
        );

        let decoded: Receipt = serde_json::from_value(value).expect("receipt deserializes");
        assert_eq!(decoded, receipt);
    }

    #[test]
    fn receipt_serializes_missing_exit_code_as_null() {
        let receipt = Receipt {
            contract_version: RECEIPT_CONTRACT_VERSION,
            repo: "ai-draw".to_string(),
            action: "missing".to_string(),
            status: "failed".to_string(),
            exit_code: None,
            error: "action not defined: missing (available: package)".to_string(),
            data: ReceiptData {
                result: serde_json::Value::Null,
                artifact: BTreeMap::new(),
            },
        };

        let value = serde_json::to_value(&receipt).expect("receipt serializes");
        assert_eq!(value["exitCode"], serde_json::Value::Null);
        assert_eq!(value["contractVersion"], 1);
    }
}
