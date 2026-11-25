//! Cross-platform action execution, output capture, and receipt construction.

use std::collections::BTreeMap;
use std::io::{Read, Write};
#[cfg(windows)]
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use crate::error::{EucliRunError, Result};
use crate::types::{
    ActionDef, ExecOptions, ExecResult, Receipt, ReceiptData, RECEIPT_CONTRACT_VERSION,
};

/// Size of each chunk drained from the child process stdout pipe.
const STDOUT_CHUNK_SIZE: usize = 4096;

/// Parses trimmed stdout as JSON, falling back to `Value::Null`.
pub fn parse_json_output(stdout: &str) -> serde_json::Value {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return serde_json::Value::Null;
    }
    match serde_json::from_str(trimmed) {
        Ok(value) => value,
        Err(_) => serde_json::Value::Null,
    }
}

/// Projects action-declared dotted paths out of a JSON result into string artifacts.
pub fn extract_artifact(
    spec: &BTreeMap<String, String>,
    result: &serde_json::Value,
) -> BTreeMap<String, String> {
    let mut artifact = BTreeMap::new();
    for (field, dotted_path) in spec {
        if let Some(serde_json::Value::String(value)) = resolve_dotted_path(result, dotted_path) {
            artifact.insert(field.clone(), value.clone());
        }
    }
    artifact
}

/// Walks `dotted_path` through nested JSON objects, returning the addressed value.
fn resolve_dotted_path<'a>(
    value: &'a serde_json::Value,
    dotted_path: &str,
) -> Option<&'a serde_json::Value> {
    let mut current = value;
    for segment in dotted_path.split('.') {
        match current {
            serde_json::Value::Object(map) => current = map.get(segment)?,
            _ => return None,
        }
    }
    Some(current)
}

/// Builds a failed receipt for errors raised before command execution.
pub fn failure_receipt(repo: &str, action: &str, error: impl Into<String>) -> Receipt {
    Receipt {
        contract_version: RECEIPT_CONTRACT_VERSION,
        repo: repo.to_string(),
        action: action.to_string(),
        status: "failed".to_string(),
        exit_code: None,
        error: error.into(),
        data: ReceiptData {
            result: serde_json::Value::Null,
            artifact: BTreeMap::new(),
        },
    }
}

/// Formats a receipt as `<prefix><compact_json>\n`.
pub fn format_receipt_line(prefix: &str, receipt: &Receipt) -> Result<String> {
    let json = serde_json::to_string(receipt).map_err(|source| {
        EucliRunError::ExecutionFailed(format!("failed to serialize receipt: {source}"))
    })?;
    Ok(format!("{prefix}{json}\n"))
}

/// Executes one action and captures its stdout, exit status, and receipt data.
pub fn execute_action(
    repo: &str,
    action_name: &str,
    action: &ActionDef,
    options: &ExecOptions,
) -> Result<ExecResult> {
    if action.command.trim().is_empty() {
        return Err(EucliRunError::EmptyActionCommand(action_name.to_string()));
    }
    if !action.cwd.is_dir() {
        return Err(EucliRunError::ExecutionFailed(format!(
            "working directory does not exist: {}",
            action.cwd.display()
        )));
    }

    let (mut command, _temp_file_guard) = build_command(action, options)?;
    command
        .current_dir(&action.cwd)
        .envs(&action.env)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(if options.stream_stderr {
            Stdio::inherit()
        } else {
            Stdio::null()
        });

    let mut child = command.spawn().map_err(|source| {
        EucliRunError::ExecutionFailed(format!("failed to spawn action command: {source}"))
    })?;

    let captured_bytes = capture_stdout(&mut child, options.stream_stdout)?;
    let status = child.wait().map_err(|source| {
        EucliRunError::ExecutionFailed(format!("failed to wait for action command: {source}"))
    })?;

    let exit_code = status.code().unwrap_or(-1);
    let stdout_text = String::from_utf8_lossy(&captured_bytes);
    let raw_stdout_was_empty = captured_bytes.is_empty();
    let raw_stdout_ended_with_newline = captured_bytes.ends_with(b"\n");

    let result = parse_json_output(&stdout_text);
    let artifact = extract_artifact(&action.artifact, &result);
    let receipt = Receipt {
        contract_version: RECEIPT_CONTRACT_VERSION,
        repo: repo.to_string(),
        action: action_name.to_string(),
        status: if exit_code == 0 {
            "succeeded"
        } else {
            "failed"
        }
        .to_string(),
        exit_code: Some(exit_code),
        error: String::new(),
        data: ReceiptData { result, artifact },
    };

    Ok(ExecResult {
        receipt,
        raw_stdout_ended_with_newline,
        raw_stdout_was_empty,
    })
}

/// Drains the child's stdout pipe in chunks, optionally teeing bytes to the parent stdout.
fn capture_stdout(child: &mut Child, stream: bool) -> Result<Vec<u8>> {
    let mut child_stdout = child.stdout.take().ok_or_else(|| {
        EucliRunError::ExecutionFailed("action command stdout was not captured".to_string())
    })?;
    let mut captured_bytes = Vec::new();
    let mut buffer = [0_u8; STDOUT_CHUNK_SIZE];
    let mut parent_stdout = if stream {
        Some(std::io::stdout())
    } else {
        None
    };

    loop {
        let read = child_stdout.read(&mut buffer).map_err(|source| {
            EucliRunError::ExecutionFailed(format!(
                "failed to read action command stdout: {source}"
            ))
        })?;
        if read == 0 {
            break;
        }
        captured_bytes.extend_from_slice(&buffer[..read]);
        if let Some(parent_stdout) = parent_stdout.as_mut() {
            parent_stdout.write_all(&buffer[..read]).map_err(|source| {
                EucliRunError::ExecutionFailed(format!(
                    "failed to stream action command stdout: {source}"
                ))
            })?;
            parent_stdout.flush().map_err(|source| {
                EucliRunError::ExecutionFailed(format!(
                    "failed to flush action command stdout: {source}"
                ))
            })?;
        }
    }

    Ok(captured_bytes)
}

/// Builds the platform-appropriate shell command, plus a guard owning any temporary script.
#[cfg(windows)]
fn build_command(action: &ActionDef, options: &ExecOptions) -> Result<(Command, TempFileGuard)> {
    let script_path =
        std::env::temp_dir().join(format!("eucli-run-cmd-{}.cmd", uuid::Uuid::new_v4()));
    let mut script = String::from("@echo off\r\n");
    script.push_str(&action.command);
    if options.extra_args.is_empty() {
        script.push_str("\r\n");
    } else {
        script.push_str(" %*\r\n");
    }

    let guard = TempFileGuard::new(script_path.clone());
    std::fs::write(&script_path, script).map_err(|source| EucliRunError::Io {
        context: format!(
            "failed to write temporary command script: {}",
            script_path.display()
        ),
        source,
    })?;

    let mut command = Command::new("cmd");
    command
        .arg("/C")
        .arg(&script_path)
        .args(&options.extra_args);
    Ok((command, guard))
}

/// Builds the platform-appropriate shell command, plus a guard owning any temporary script.
#[cfg(not(windows))]
fn build_command(action: &ActionDef, options: &ExecOptions) -> Result<(Command, TempFileGuard)> {
    let mut command = Command::new("sh");
    if options.extra_args.is_empty() {
        command.arg("-c").arg(&action.command);
    } else {
        command
            .arg("-c")
            .arg(format!("{} \"$@\"", action.command))
            .arg("--")
            .args(&options.extra_args);
    }
    Ok((command, TempFileGuard))
}

/// Removes the temporary `.cmd` script when the guard is dropped.
#[cfg(windows)]
struct TempFileGuard {
    path: PathBuf,
}

#[cfg(windows)]
impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

#[cfg(windows)]
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Inert stand-in on platforms that need no temporary script.
#[cfg(not(windows))]
struct TempFileGuard;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;
    use tempfile::tempdir;

    #[cfg(windows)]
    const JSON_OUTPUT_COMMAND: &str =
        r#"echo {"manifest":{"archive":{"name":"app.zip"}},"zipPath":"out/app.zip"}"#;
    #[cfg(not(windows))]
    const JSON_OUTPUT_COMMAND: &str =
        r#"echo '{"manifest":{"archive":{"name":"app.zip"}},"zipPath":"out/app.zip"}'"#;

    #[cfg(windows)]
    const FAILING_JSON_COMMAND: &str = r#"echo {"status":"boom"} && exit /b 3"#;
    #[cfg(not(windows))]
    const FAILING_JSON_COMMAND: &str = r#"echo '{"status":"boom"}' && exit 3"#;

    #[cfg(windows)]
    const ENV_ECHO_COMMAND: &str = r#"echo {"value":"%EUCLI_TEST_ENV%"}"#;
    #[cfg(not(windows))]
    const ENV_ECHO_COMMAND: &str = r#"echo "{\"value\":\"$EUCLI_TEST_ENV\"}""#;

    #[cfg(windows)]
    const EXTRA_ARGS_COMMAND: &str = "echo > extra-args.txt";
    #[cfg(not(windows))]
    const EXTRA_ARGS_COMMAND: &str = r"printf '%s\n' > extra-args.txt";

    const FAILING_EXIT_CODE: i32 = 3;

    fn quiet_options() -> ExecOptions {
        ExecOptions {
            stream_stdout: false,
            stream_stderr: false,
            extra_args: Vec::new(),
        }
    }

    fn action_in(dir: &Path, command: &str) -> ActionDef {
        ActionDef {
            command: command.to_string(),
            cwd: dir.to_path_buf(),
            env: BTreeMap::new(),
            artifact: BTreeMap::new(),
        }
    }

    #[test]
    fn parse_json_output_returns_null_for_empty_and_whitespace_only() {
        assert_eq!(parse_json_output(""), serde_json::Value::Null);
        assert_eq!(parse_json_output("  \r\n\t "), serde_json::Value::Null);
    }

    #[test]
    fn parse_json_output_returns_null_for_plain_text() {
        assert_eq!(parse_json_output("hello world"), serde_json::Value::Null);
        assert_eq!(parse_json_output("{not json}"), serde_json::Value::Null);
    }

    #[test]
    fn parse_json_output_parses_objects_and_arrays() {
        assert_eq!(
            parse_json_output(r#"{"ok":true,"count":2}"#),
            json!({ "ok": true, "count": 2 })
        );
        assert_eq!(parse_json_output("[1, 2, 3]"), json!([1, 2, 3]));
    }

    #[test]
    fn parse_json_output_ignores_surrounding_whitespace() {
        assert_eq!(
            parse_json_output("\r\n  {\"ok\":true} \t\n"),
            json!({ "ok": true })
        );
    }

    #[test]
    fn extract_artifact_resolves_flat_and_nested_paths() {
        let result = json!({
            "zipPath": "out/app.zip",
            "sha256": "abc123",
            "manifest": { "archive": { "name": "app.zip" } }
        });
        let spec = BTreeMap::from([
            ("path".to_string(), "zipPath".to_string()),
            ("sha256".to_string(), "sha256".to_string()),
            ("name".to_string(), "manifest.archive.name".to_string()),
        ]);

        let artifact = extract_artifact(&spec, &result);

        assert_eq!(
            artifact,
            BTreeMap::from([
                ("name".to_string(), "app.zip".to_string()),
                ("path".to_string(), "out/app.zip".to_string()),
                ("sha256".to_string(), "abc123".to_string()),
            ])
        );
    }

    #[test]
    fn extract_artifact_skips_missing_and_non_string_values() {
        let result = json!({
            "number": 42,
            "flag": true,
            "nothing": null,
            "list": ["a"],
            "object": { "inner": "value" },
            "nested": { "count": 3 }
        });
        let spec = BTreeMap::from([
            ("number".to_string(), "number".to_string()),
            ("flag".to_string(), "flag".to_string()),
            ("nothing".to_string(), "nothing".to_string()),
            ("list".to_string(), "list".to_string()),
            ("object".to_string(), "object".to_string()),
            ("count".to_string(), "nested.count".to_string()),
            ("missing".to_string(), "nested.missing".to_string()),
            ("deep".to_string(), "missing.deep".to_string()),
            ("through_number".to_string(), "number.deeper".to_string()),
        ]);

        assert!(extract_artifact(&spec, &result).is_empty());
    }

    #[test]
    fn failure_receipt_describes_pre_spawn_failure() {
        let receipt = failure_receipt("ai-draw", "package", "action not defined");

        assert_eq!(receipt.contract_version, RECEIPT_CONTRACT_VERSION);
        assert_eq!(receipt.repo, "ai-draw");
        assert_eq!(receipt.action, "package");
        assert_eq!(receipt.status, "failed");
        assert_eq!(receipt.exit_code, None);
        assert_eq!(receipt.error, "action not defined");
        assert_eq!(receipt.data.result, serde_json::Value::Null);
        assert!(receipt.data.artifact.is_empty());
    }

    #[test]
    fn format_receipt_line_emits_compact_single_line_with_prefix_and_newline() {
        let receipt = failure_receipt("ai-draw", "package", "boom");

        let line = format_receipt_line("EUCLI-RUN-RECEIPT: ", &receipt).expect("receipt formats");

        assert_eq!(
            line,
            concat!(
                "EUCLI-RUN-RECEIPT: ",
                r#"{"contractVersion":1,"repo":"ai-draw","action":"package","#,
                r#""status":"failed","exitCode":null,"error":"boom","#,
                r#""data":{"result":null,"artifact":{}}}"#,
                "\n"
            )
        );
        assert!(line.ends_with('\n'));
        assert_eq!(line.matches('\n').count(), 1);
    }

    #[test]
    fn execute_action_captures_plain_text_success() {
        let dir = tempdir().expect("temp dir");
        let action = action_in(dir.path(), "echo hello");

        let outcome = execute_action("repo", "hello", &action, &quiet_options()).expect("executes");

        assert_eq!(
            outcome.receipt,
            Receipt {
                contract_version: RECEIPT_CONTRACT_VERSION,
                repo: "repo".to_string(),
                action: "hello".to_string(),
                status: "succeeded".to_string(),
                exit_code: Some(0),
                error: String::new(),
                data: ReceiptData {
                    result: serde_json::Value::Null,
                    artifact: BTreeMap::new(),
                },
            }
        );
        assert!(!outcome.raw_stdout_was_empty);
        assert!(outcome.raw_stdout_ended_with_newline);
    }

    #[test]
    fn execute_action_parses_json_and_extracts_nested_artifacts() {
        let dir = tempdir().expect("temp dir");
        let mut action = action_in(dir.path(), JSON_OUTPUT_COMMAND);
        action
            .artifact
            .insert("zip_path".to_string(), "zipPath".to_string());
        action.artifact.insert(
            "archive_name".to_string(),
            "manifest.archive.name".to_string(),
        );
        action
            .artifact
            .insert("absent".to_string(), "manifest.absent".to_string());

        let outcome =
            execute_action("ai-draw", "package", &action, &quiet_options()).expect("executes");

        assert_eq!(outcome.receipt.status, "succeeded");
        assert_eq!(outcome.receipt.exit_code, Some(0));
        assert_eq!(
            outcome.receipt.data.result,
            json!({
                "manifest": { "archive": { "name": "app.zip" } },
                "zipPath": "out/app.zip"
            })
        );
        assert_eq!(
            outcome.receipt.data.artifact,
            BTreeMap::from([
                ("archive_name".to_string(), "app.zip".to_string()),
                ("zip_path".to_string(), "out/app.zip".to_string()),
            ])
        );
    }

    #[test]
    fn execute_action_preserves_failure_exit_code_and_json_output() {
        let dir = tempdir().expect("temp dir");
        let action = action_in(dir.path(), FAILING_JSON_COMMAND);

        let outcome = execute_action("repo", "fails", &action, &quiet_options()).expect("executes");

        assert_eq!(outcome.receipt.status, "failed");
        assert_eq!(outcome.receipt.exit_code, Some(FAILING_EXIT_CODE));
        assert_eq!(outcome.receipt.error, "");
        assert_eq!(outcome.receipt.data.result, json!({ "status": "boom" }));
    }

    #[test]
    fn execute_action_injects_action_environment() {
        let dir = tempdir().expect("temp dir");
        let mut action = action_in(dir.path(), ENV_ECHO_COMMAND);
        action
            .env
            .insert("EUCLI_TEST_ENV".to_string(), "from-env".to_string());

        let outcome = execute_action("repo", "env", &action, &quiet_options()).expect("executes");

        assert_eq!(outcome.receipt.status, "succeeded");
        assert_eq!(outcome.receipt.data.result, json!({ "value": "from-env" }));
    }

    #[test]
    fn execute_action_rejects_empty_command() {
        let dir = tempdir().expect("temp dir");
        let action = action_in(dir.path(), "  \r\n ");

        let error =
            execute_action("repo", "empty", &action, &quiet_options()).expect_err("rejected");

        assert!(matches!(
            error,
            EucliRunError::EmptyActionCommand(ref name) if name == "empty"
        ));
    }

    #[test]
    fn execute_action_rejects_missing_working_directory() {
        let dir = tempdir().expect("temp dir");
        let missing_cwd = dir.path().join("missing");
        let action = action_in(&missing_cwd, "echo hello");

        let error =
            execute_action("repo", "no-cwd", &action, &quiet_options()).expect_err("rejected");

        assert!(matches!(
            error,
            EucliRunError::ExecutionFailed(ref message)
                if message.contains("working directory does not exist")
                    && message.contains(&missing_cwd.display().to_string())
        ));
    }

    #[test]
    fn execute_action_passes_extra_args_to_command() {
        let dir = tempdir().expect("temp dir");
        let action = action_in(dir.path(), EXTRA_ARGS_COMMAND);
        let options = ExecOptions {
            stream_stdout: false,
            stream_stderr: false,
            extra_args: vec!["alpha".to_string(), "beta".to_string()],
        };

        execute_action("repo", "args", &action, &options).expect("executes");

        let captured = std::fs::read_to_string(dir.path().join("extra-args.txt"))
            .expect("extra args were written");
        let tokens: Vec<&str> = captured.split_whitespace().collect();
        assert_eq!(tokens, vec!["alpha", "beta"]);
    }
}
