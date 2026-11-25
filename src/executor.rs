//! Cross-platform action execution, output capture, and receipt construction.

use std::collections::BTreeMap;

use crate::error::Result;
use crate::types::{ActionDef, ExecOptions, ExecResult, Receipt};

/// Parses trimmed stdout as JSON, falling back to `Value::Null`.
#[allow(unused_variables)]
pub fn parse_json_output(stdout: &str) -> serde_json::Value {
    todo!()
}

/// Projects action-declared dotted paths out of a JSON result into string artifacts.
#[allow(unused_variables)]
pub fn extract_artifact(
    spec: &BTreeMap<String, String>,
    result: &serde_json::Value,
) -> BTreeMap<String, String> {
    todo!()
}

/// Builds a failed receipt for errors raised before command execution.
#[allow(unused_variables)]
pub fn failure_receipt(repo: &str, action: &str, error: impl Into<String>) -> Receipt {
    todo!()
}

/// Formats a receipt as `<prefix><compact_json>\n`.
#[allow(unused_variables)]
pub fn format_receipt_line(prefix: &str, receipt: &Receipt) -> Result<String> {
    todo!()
}

/// Executes one action and captures its stdout, exit status, and receipt data.
#[allow(unused_variables)]
pub fn execute_action(
    repo: &str,
    action_name: &str,
    action: &ActionDef,
    options: &ExecOptions,
) -> Result<ExecResult> {
    todo!()
}
