# T05 — Implement Action Executor & Receipt Formatter (`src/executor.rs`)

## Objective
Implement `src/executor.rs` completely according to `docs/ARCHITECTURE.md` (Section 4) and the exact public function signatures already declared in `src/executor.rs`.

## Scope
**ONLY edit `src/executor.rs`.** Do NOT modify any other file.

## Functional Requirements

1. **`parse_json_output(stdout: &str) -> serde_json::Value`**
   - Trim `stdout`. If empty, return `serde_json::Value::Null`.
   - Try `serde_json::from_str::<serde_json::Value>(trimmed)`. On `Ok(v)` return `v`, on `Err(_)` return `serde_json::Value::Null`.

2. **`extract_artifact(spec: &BTreeMap<String, String>, result: &serde_json::Value) -> BTreeMap<String, String>`**
   - For each `(field, dotted_path)` in `spec`:
     - Walk `dotted_path.split('.')` down `result`: at each segment, current value must be `Value::Object(map)` and contain that exact key; otherwise stop (no match).
     - If final resolved value is `Value::String(s)`, insert `(field.clone(), s.clone())` into output map.
     - Non-string values (numbers, booleans, arrays, objects, null) are skipped.

3. **`failure_receipt(repo: &str, action: &str, error: impl Into<String>) -> Receipt`**
   - Return:
     ```rust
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
     ```

4. **`format_receipt_line(prefix: &str, receipt: &Receipt) -> Result<String>`**
   - Serialize `receipt` using compact `serde_json::to_string(receipt)` (single line, no pretty-print newlines).
   - Return `Ok(format!("{prefix}{json}\n"))`.

5. **`execute_action(repo: &str, action_name: &str, action: &ActionDef, options: &ExecOptions) -> Result<ExecResult>`**
   - If `action.command.trim().is_empty()`: return `Err(EucliRunError::EmptyActionCommand(action_name.to_string()))`.
   - Validate `action.cwd.is_dir()` -> else `Err(EucliRunError::ExecutionFailed(format!("working directory does not exist: {}", action.cwd.display())))`.
   - Build shell command:
     - **Windows (`#[cfg(windows)]`)**:
       - Create temp script path: `std::env::temp_dir().join(format!("eucli-run-cmd-{}.cmd", uuid::Uuid::new_v4()))`.
       - Write `@echo off\r\n` + `&action.command` + (if `options.extra_args.is_empty()` { `"\r\n"` } else { `" %*\r\n"` }).
       - Guard cleanup with a Drop struct (`TempFileGuard`) so the `.cmd` file is ALWAYS removed even on error or panic.
       - Spawn `Command::new("cmd")` with arg `"/C"`, arg `&script_path`, and `.args(&options.extra_args)`.
     - **Unix (`#[cfg(not(windows))]`)**:
       - If `options.extra_args.is_empty()`: `Command::new("sh").arg("-c").arg(&action.command)`.
       - Else: `Command::new("sh").arg("-c").arg(format!("{} \"$@\"", action.command)).arg("--").args(&options.extra_args)`.
   - Set `.current_dir(&action.cwd)` and `.envs(&action.env)`.
   - Configure stdio:
     - `.stdin(Stdio::inherit())`
     - `.stdout(Stdio::piped())`
     - `.stderr(if options.stream_stderr { Stdio::inherit() } else { Stdio::null() })`
   - Spawn child process (on spawn error -> `Err(EucliRunError::ExecutionFailed(...))`).
   - Read child's `stdout` in chunks (`[u8; 4096]`):
     - Append bytes to `Vec<u8>` buffer.
     - If `options.stream_stdout` is true, immediately write the chunk to `std::io::stdout()` and flush.
   - Wait for child exit status: `let exit_code = status.code().unwrap_or(-1);`.
   - Convert captured stdout via `String::from_utf8_lossy(&captured_bytes)`.
   - Compute:
     - `raw_stdout_was_empty = captured_bytes.is_empty()`
     - `raw_stdout_ended_with_newline = captured_bytes.ends_with(b"\n")`
   - Parse `result = parse_json_output(&stdout_text)`.
   - Extract `artifact = extract_artifact(&action.artifact, &result)`.
   - Build `Receipt`:
     - `status`: `"succeeded"` if `exit_code == 0` else `"failed"`
     - `exit_code`: `Some(exit_code)`
     - `error`: `String::new()`
     - `data`: `ReceiptData { result, artifact }`
   - Return `Ok(ExecResult { receipt, raw_stdout_ended_with_newline, raw_stdout_was_empty })`.

## Unit Tests Required (in `src/executor.rs` `#[cfg(test)] mod tests`)
Cover at minimum:
- `parse_json_output` on empty, non-JSON plain text, valid JSON object, JSON with leading/trailing whitespace.
- `extract_artifact` on flat keys, nested dotted paths (`Manifest.archive.name`), missing keys, non-string leaf values (ignored).
- `failure_receipt` & `format_receipt_line` produce compact single-line JSON with exact prefix and trailing `\n`.
- `execute_action` real command tests (using `stream_stdout: false, stream_stderr: false` so test output stays clean):
  - Succeeding command outputting plain text (`exit_code: Some(0)`, `result: null`).
  - Succeeding command outputting JSON + nested artifact extraction.
  - Failing command (non-zero exit code) preserves `exit_code`, `status: "failed"`, and still parses JSON output if present.
  - Environment variable injection (`action.env`) reaches the spawned command.
  - Empty command returns `EmptyActionCommand`.
  - Extra args passthrough reaches the spawned command.

## Verification
```powershell
cargo test executor
cargo clippy --all-targets
```
All tests in `executor` MUST pass with zero warnings in `src/executor.rs`.

## Git Commit
Stage `src/executor.rs` and commit on the current branch with message:
`feat(executor): implement cross-platform command runner and receipt builder`
