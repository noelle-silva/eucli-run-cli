# `eucli-run` Architecture & Specification

`eucli-run` is a standalone, single-binary Rust CLI tool for **repository-agnostic, location-agnostic repository registration and command dispatch**.

It replaces the old two-script architecture (`fast-window/.fast-window-dev-protocol/fast-window-dev-tool.mjs` + per-repo copied `fast-window-dev-tool.mjs`) with one unified CLI binary (`eucli-run`). Repositories only keep a declarative JSON action dictionary; no per-repo runtime scripts are needed.

---

## 1. Binary & Crate Identity

- Package name: `eucli-run-cli`
- Binary name: `eucli-run` (Windows: `eucli-run.exe`)
- Rust edition: `2021`
- Dependencies: `clap` (derive), `serde` (derive), `serde_json`, `thiserror`, `uuid` (v4)
- Dev-dependencies: `tempfile`

---

## 2. Registry & Config Resolution

`eucli-run` runs in **pure portable mode**: all configuration lives next to the executable. Registry file path resolution:

1. Explicit CLI global flag `--registry <PATH>`, when passed.
2. Otherwise `<dir_of_current_exe>/registry.json`, where `<dir_of_current_exe>` comes from `std::env::current_exe()?.parent()`.

No OS config directory (`%APPDATA%`, `~/.config`, …) and no environment variable (`EUCLI_RUN_REGISTRY`, `EUCLI_RUN_CONFIG_DIR`, `APPDATA`, `HOME`) participates in resolution. Copying the binary to another directory creates an independent instance with its own registry.

Failure modes:
- `std::env::current_exe()` failure → `EucliRunError::Io { context: "locate current executable", source }`.
- Executable path without a parent directory → `EucliRunError::ExeDirNotFound` (`cannot determine executable directory for portable registry`).

### `registry.json` Schema (v1)

```json
{
  "version": 1,
  "repos": {
    "ai-draw": {
      "path": "E:\\eucli-project\\fast-window-series\\ai-draw-dev-space\\ai-draw",
      "manifest": null
    }
  }
}
```

- Keys in `repos` MUST be serialized in deterministic ascending lexicographical order (`BTreeMap<String, RepoEntry>`).
- `version` MUST be `1`.
- `path` MUST be a non-empty absolute path string.
- `manifest` is `Option<String>` (when `Some(p)`, specifies explicit action manifest path relative to `path` or absolute; when `None`, uses automatic discovery).
- Output file is formatted with 2-space pretty JSON plus trailing newline (`\n`).
- Parent directories of the registry file MUST be created automatically on write.

### Repo ID Validation (`is_safe_repo_id`)

A repo ID is valid if and only if:
- Non-empty
- Not `"."` and not `".."`
- Contains no `'/'`, `'\\'`, or `'\0'`
- Matches ASCII characters `[A-Za-z0-9._-]` only (every byte satisfies `b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')`)

### Legacy Import Format (`import-legacy`)

Supports importing legacy `app-registry.json`:
```json
{
  "apps": {
    "ai-draw": "E:\\path\\to\\ai-draw"
  }
}
```
Each entry is validated and inserted into `registry.json` with `manifest: None`.

---

## 3. Per-Repo Action Manifest Discovery & Schema

Given a registered repository root directory `<repo_root>` and optional explicit `manifest` override:

### Discovery Order
1. If `entry.manifest` is `Some(p)`: resolve `p` (if relative, relative to `<repo_root>`). Must exist and be a file.
2. `<repo_root>/eucli-run.json`
3. `<repo_root>/.eucli-run/actions.json`
4. `<repo_root>/.fast-window-dev-protocol/fast-window-dev-protocol.json` (seamless compatibility with existing FastWindow repositories)

If none exist, return `EucliRunError::ManifestNotFound`.

### Working Directory (`cwd`) Semantics
- Let `<manifest_dir>` be the parent directory of the discovered manifest file.
  - For `<repo_root>/eucli-run.json`, `<manifest_dir>` is `<repo_root>`.
  - For `<repo_root>/.fast-window-dev-protocol/fast-window-dev-protocol.json`, `<manifest_dir>` is `<repo_root>/.fast-window-dev-protocol`.
- Top-level `cwd` field in manifest (optional string, defaults to `"."`): resolved relative to `<manifest_dir>` (or used directly if absolute). This is the manifest default working directory.
- Action-level `cwd` field (optional string): if present, overrides top-level `cwd` and is resolved relative to `<manifest_dir>` (or used directly if absolute).

### Manifest JSON Schema

```json
{
  "$comment": "optional comment, ignored",
  "runner": "optional legacy field, ignored",
  "cwd": ".",
  "actions": {
    "helloworld": "echo helloworld",
    "package": {
      "command": "node ../scripts/package-app.mjs",
      "cwd": ".",
      "env": { "NODE_ENV": "production" },
      "artifact": {
        "path": "zipPath",
        "name": "zipName",
        "sha256": "sha256"
      }
    }
  }
}
```

Validation rules:
- Top-level MUST be a JSON object. Unknown top-level keys (such as `$comment`, `runner`) MUST be ignored without error.
- `actions` MUST be a JSON object (if omitted or `null`, treated as empty map `{}`). If present and not an object, return `EucliRunError::InvalidManifest`.
- Each action name in `actions` MUST be non-empty.
- Each action value MUST be either:
  1. A JSON string: treated as `{ command: s, cwd: None, env: {}, artifact: {} }`.
  2. A JSON object with:
     - `command`: optional string (defaults to `""`; non-string is an error). Note: empty/whitespace command is allowed at parse time or rejected when executed with `EucliRunError::EmptyActionCommand`.
     - `cwd`: optional string (non-string is an error).
     - `env`: optional object mapping non-empty string keys to string values (non-object or non-string value is an error).
     - `artifact`: optional object mapping string field names to string dotted paths (non-object or non-string value is an error).
     - Unknown action keys (such as legacy `storePackage`) MUST be ignored without error.

---

## 4. Command Execution & Receipt Contract

### Shell Execution
- Given `command: &str`, `cwd: &Path`, `env: &BTreeMap<String, String>`, and `extra_args: &[String]`:
  - **Windows (`#[cfg(windows)]`)**:
    - Write a temporary `.cmd` file in `std::env::temp_dir()` named `eucli-run-cmd-<uuid>.cmd` containing:
      ```cmd
      @echo off
      <command> %*
      ```
      Wait: only append ` %*` when `extra_args` is non-empty! When `extra_args` is empty, write `@echo off\r\n<command>\r\n` verbatim so shell constructs like `&&`, `||`, redirections, and multiline strings are never broken by trailing `%*`. When `extra_args` is non-empty, write `@echo off\r\n<command> %*\r\n` and pass `extra_args` after the script path to `cmd /C <script_path> <extra_args...>`.
    - Clean up the temporary `.cmd` file unconditionally via RAII `Drop` guard.
  - **Unix (`#[cfg(not(windows))]`)**:
    - When `extra_args` is empty: run `sh -c <command>`.
    - When `extra_args` is non-empty: run `sh -c "<command> \"\$@\"" -- <extra_args...>`.
- Environment variables: inherit parent process environment and overlay `action.env`.
- Standard I/O:
  - `stdin`: `Stdio::inherit()`
  - `stdout`: `Stdio::piped()` — read on a background thread in chunks, append to UTF-8 (lossy) capture buffer, and when `stream_stdout == true`, immediately write raw bytes to parent `stdout` and flush.
  - `stderr`: `Stdio::piped()` (or `Stdio::inherit()` when `stream_stderr == true`) — always streamed live to parent `stderr`.

### Result Parsing & Artifact Extraction
- `data.result`: trim captured `stdout`. If non-empty and valid JSON (`serde_json::from_str::<serde_json::Value>`), store that JSON value; otherwise `serde_json::Value::Null`.
- `data.artifact`: `BTreeMap<String, String>`. For each `(field, dotted_path)` in `action.artifact`:
  - Split `dotted_path` by `'.'`. Traverse `data.result` object keys segment by segment.
  - If the resolved value is a JSON string (`Value::String(s)`), insert `(field, s)`. Otherwise omit that field.

### Receipt Schema (Contract Version 1)

```json
{
  "contractVersion": 1,
  "repo": "ai-draw",
  "action": "package",
  "status": "succeeded",
  "exitCode": 0,
  "error": "",
  "data": {
    "result": null,
    "artifact": {}
  }
}
```

- `contractVersion`: always `1` (u32)
- `repo`: repository ID (string)
- `action`: action name (string)
- `status`: `"succeeded"` when `exitCode == Some(0)` and `error.is_empty()`, otherwise `"failed"`
- `exitCode`: `Option<i32>` (`null` if failed before spawning command)
- `error`: error string from `eucli-run` itself; `""` when command ran normally (even if exit code != 0)
- `data`: `{ "result": Value, "artifact": BTreeMap<String, String> }`
- Receipt line format (when `--receipt` is enabled):
  - Default prefix: `EUCLI-RUN-RECEIPT: ` (overridable via `--receipt-prefix <PREFIX>`, e.g. `FAST-WINDOW-DEV-RECEIPT: `)
  - Must start on a fresh line (if streamed stdout was non-empty and did not end with `\n`, write `\n` first).
  - Compact single-line JSON followed by `\n`.

---

## 5. CLI Interface (`eucli-run`)

Global option:
- `--registry <PATH>`

Subcommands:
1. `eucli-run register <ID> <PATH> [--manifest <PATH>]`
   - Validates `<ID>`, validates `<PATH>` is absolute and exists and has a valid discoverable manifest (or specified `--manifest`).
   - Saves to registry. Prints confirmation (`Registered <id> -> <path>` or `Updated <id>: <old> -> <new>`).
2. `eucli-run unregister <ID>`
   - Removes `<ID>` from registry. Fails if `<ID>` is not registered.
3. `eucli-run list [--json]`
   - Inspects all registered repos in sorted order without stopping on first error.
   - Text output: `[OK]  <id>  <path> (<n> actions)` or `[ERR] <id>  <error>`.
   - JSON output: array of inspection objects `{ id, path, ok, manifest, actionsCount, error }`.
   - Exits with code `1` if any registered repo is broken (`!ok`), else `0`.
4. `eucli-run path <ID>`
   - Resolves `<ID>` (must exist and be a directory) and prints ONLY the absolute path on a single line to stdout.
5. `eucli-run actions <ID> [--json]`
   - Lists all action names (sorted) for `<ID>` and their command summary.
6. `eucli-run run <ID> <ACTION> [--receipt] [--receipt-prefix <PREFIX>] [--json] [-- <EXTRA_ARGS>...]`
   - `--json`: suppresses raw stdout streaming (`stream_stdout = false`) and prints ONLY the compact JSON receipt to stdout (stderr still streams live).
   - `--receipt`: streams raw stdout live, then appends `<PREFIX><compact_json>\n` on stdout.
   - Neither flag: streams raw stdout & stderr live directly.
   - If execution fails BEFORE spawning (e.g., repo not registered, action undefined): when `--receipt` or `--json` is set, still emits a failure receipt (`exitCode: null`, `status: "failed"`, `error: "..."`) and exits non-zero.
   - Exit code: `0` if succeeded; if child exited with non-zero code `c`, exit with `c` (clamped to `1` if `0`); if pre-spawn error, exit `1`.
7. `eucli-run import-legacy <LEGACY_FILE> [--strict]`
   - Reads `{ "apps": { "<id>": "<abs_path>" } }`, validates and registers each valid entry into the current registry.
   - Without `--strict`: skips invalid/missing entries and prints warnings to stderr, imports all valid ones.
   - With `--strict`: fails without writing if any entry is invalid.

---

## 6. Rust Module Layout

```text
src/
├── lib.rs        # Public module exports
├── main.rs       # Binary entrypoint (parses CLI, dispatches, sets exit code)
├── error.rs      # EucliRunError enum (thiserror)
├── types.rs      # Shared data structures (RegistryFile, RepoEntry, Manifest, ActionDef, Receipt, InspectionResult)
├── registry.rs   # Registry path resolution, load/save, register/unregister/resolve/list/import_legacy
├── manifest.rs   # Action manifest discovery, JSON parsing, cwd resolution
├── executor.rs   # Cross-platform command execution, stdout tee/capture, JSON/artifact extraction, receipt formatting
└── cli.rs        # clap CLI definitions and command handlers
```
