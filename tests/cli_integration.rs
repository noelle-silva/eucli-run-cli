//! End-to-end tests that drive the compiled `eucli-run` binary through its real CLI surface.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};
use tempfile::TempDir;

/// Compiled binary under test.
const BIN: &str = env!("CARGO_BIN_EXE_eucli-run");
/// Default receipt line prefix.
const DEFAULT_RECEIPT_PREFIX: &str = "EUCLI-RUN-RECEIPT: ";
/// Overridden receipt line prefix used by the FastWindow compatibility flow.
const CUSTOM_RECEIPT_PREFIX: &str = "FAST-WINDOW-DEV-RECEIPT: ";
/// Exit code used by the failing action fixture.
const FAIL_EXIT_CODE: i32 = 3;

const HELLO_COMMAND: &str = "echo hello";

#[cfg(windows)]
const JSON_RESULT_COMMAND: &str =
    r#"echo {"zipPath":"out/app.zip","manifest":{"archive":{"name":"app.zip"}}}"#;
#[cfg(not(windows))]
const JSON_RESULT_COMMAND: &str =
    r#"echo '{"zipPath":"out/app.zip","manifest":{"archive":{"name":"app.zip"}}}'"#;

#[cfg(windows)]
const FAIL_COMMAND: &str = "exit /b 3";
#[cfg(not(windows))]
const FAIL_COMMAND: &str = "exit 3";

#[cfg(windows)]
const UNTERMINATED_COMMAND: &str = "set /p =partial<nul&exit /b 0";
#[cfg(not(windows))]
const UNTERMINATED_COMMAND: &str = "printf partial";

#[cfg(windows)]
const MARKER_COMMAND: &str = "echo marker>marker.txt";
#[cfg(not(windows))]
const MARKER_COMMAND: &str = "echo marker > marker.txt";

/// Isolated workspace with its own registry file and fixture repositories.
struct Harness {
    temp: TempDir,
    registry: PathBuf,
}

impl Harness {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("create temp workspace");
        let registry = temp.path().join("state").join("registry.json");
        Self { temp, registry }
    }

    fn root(&self) -> &Path {
        self.temp.path()
    }

    /// Creates a repository whose manifest lives at the canonical `eucli-run.json` location.
    fn create_repo(&self, name: &str, manifest: &Value) -> PathBuf {
        let repo = self.root().join(name);
        fs::create_dir_all(&repo).expect("create repo directory");
        fs::write(repo.join("eucli-run.json"), manifest.to_string()).expect("write repo manifest");
        repo
    }

    /// Runs `eucli-run` from the workspace root.
    fn run(&self, args: &[&str]) -> Output {
        self.run_in(self.root(), args)
    }

    /// Runs `eucli-run` from an arbitrary working directory.
    fn run_in(&self, cwd: &Path, args: &[&str]) -> Output {
        Command::new(BIN)
            .arg("--registry")
            .arg(&self.registry)
            .args(args)
            .current_dir(cwd)
            .output()
            .expect("spawn eucli-run")
    }

    fn registry_json(&self) -> Value {
        let text = fs::read_to_string(&self.registry).expect("read registry file");
        serde_json::from_str(&text).expect("registry file is JSON")
    }
}

/// Copies the compiled binary into `dir`, returning the copy's path.
///
/// Portable mode resolves the registry from the running executable's directory,
/// so the copy becomes a portable deployment with its own registry.
fn copy_binary_into(dir: &Path) -> PathBuf {
    let file_name = if cfg!(windows) {
        "eucli-run.exe"
    } else {
        "eucli-run"
    };
    let target = dir.join(file_name);
    fs::copy(BIN, &target).expect("copy compiled binary");
    target
}

/// Runs a portable binary with legacy config environment variables pointed at decoys.
///
/// `APPDATA`/`HOME` are stripped and the former `EUCLI_RUN_*` overrides are set to
/// decoy paths, proving the portable registry never depends on them.
fn run_portable(binary: &Path, cwd: &Path, decoys: &Path, args: &[&str]) -> Output {
    Command::new(binary)
        .args(args)
        .current_dir(cwd)
        .env_remove("APPDATA")
        .env_remove("HOME")
        .env("EUCLI_RUN_REGISTRY", decoys.join("env-registry.json"))
        .env("EUCLI_RUN_CONFIG_DIR", decoys.join("env-config"))
        .output()
        .expect("spawn portable eucli-run")
}

/// Renders a path for use as a command-line argument.
fn path_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[track_caller]
fn assert_success(output: &Output) {
    assert_eq!(
        output.status.code(),
        Some(0),
        "expected success\nstdout:\n{}\nstderr:\n{}",
        stdout_text(output),
        stderr_text(output)
    );
}

#[track_caller]
fn assert_exit_code(output: &Output, expected: i32) {
    assert_eq!(
        output.status.code(),
        Some(expected),
        "expected exit code {expected}\nstdout:\n{}\nstderr:\n{}",
        stdout_text(output),
        stderr_text(output)
    );
}

/// Extracts and decodes the receipt line carrying `prefix`.
#[track_caller]
fn receipt_line(stdout: &str, prefix: &str) -> Value {
    let line = stdout
        .lines()
        .find(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("no receipt line with prefix {prefix:?} in:\n{stdout}"));
    serde_json::from_str(&line[prefix.len()..]).expect("receipt payload is JSON")
}

/// Decodes a receipt emitted as the entire stdout in `--json` mode.
#[track_caller]
fn receipt_document(stdout: &str) -> Value {
    serde_json::from_str(stdout.trim())
        .unwrap_or_else(|error| panic!("stdout is not a single JSON receipt ({error}):\n{stdout}"))
}

#[track_caller]
fn assert_succeeded_receipt(receipt: &Value, repo: &str, action: &str) {
    assert_eq!(receipt["contractVersion"], 1);
    assert_eq!(receipt["repo"], repo);
    assert_eq!(receipt["action"], action);
    assert_eq!(receipt["status"], "succeeded");
    assert_eq!(receipt["exitCode"], 0);
    assert_eq!(receipt["error"], "");
}

#[track_caller]
fn assert_failed_receipt(receipt: &Value, repo: &str, action: &str, error_fragment: &str) {
    assert_eq!(receipt["contractVersion"], 1);
    assert_eq!(receipt["repo"], repo);
    assert_eq!(receipt["action"], action);
    assert_eq!(receipt["status"], "failed");
    assert_eq!(receipt["exitCode"], Value::Null);
    let error = receipt["error"]
        .as_str()
        .expect("receipt error is a string");
    assert!(
        error.contains(error_fragment),
        "expected receipt error containing {error_fragment:?}, got {error:?}"
    );
}

fn hello_manifest() -> Value {
    json!({
        "actions": {
            "hello": HELLO_COMMAND,
            "package": {
                "command": JSON_RESULT_COMMAND,
                "artifact": {
                    "path": "zipPath",
                    "name": "manifest.archive.name"
                }
            },
            "fail": FAIL_COMMAND,
            "partial": UNTERMINATED_COMMAND
        }
    })
}

#[test]
fn register_list_path_actions_and_unregister_round_trip() {
    let harness = Harness::new();
    let first = harness.create_repo(
        "first",
        &json!({
            "actions": {
                "beta": "echo beta",
                "alpha": "echo alpha",
                "package": { "command": JSON_RESULT_COMMAND, "artifact": { "path": "zipPath" } }
            }
        }),
    );
    let second = harness.create_repo(
        "second",
        &json!({
            "actions": {
                "beta": "echo beta",
                "alpha": "echo alpha",
                "package": { "command": JSON_RESULT_COMMAND, "artifact": { "path": "zipPath" } }
            }
        }),
    );

    let output = harness.run(&["register", "alpha-repo", &path_arg(&first)]);
    assert_success(&output);
    assert_eq!(
        stdout_text(&output).trim_end(),
        format!("Registered alpha-repo -> {}", first.display())
    );

    let registry = harness.registry_json();
    assert_eq!(registry["version"], 1);
    assert_eq!(registry["repos"]["alpha-repo"]["path"], path_arg(&first));
    assert_eq!(registry["repos"]["alpha-repo"]["manifest"], Value::Null);

    let output = harness.run(&["register", "alpha-repo", &path_arg(&second)]);
    assert_success(&output);
    assert_eq!(
        stdout_text(&output).trim_end(),
        format!(
            "Updated alpha-repo: {} -> {}",
            first.display(),
            second.display()
        )
    );

    let output = harness.run(&["list"]);
    assert_success(&output);
    let text = stdout_text(&output);
    assert!(text.contains(&format!("Registry: {}", harness.registry.display())));
    assert!(text.contains("Repositories: 1"));
    assert!(
        text.contains(&format!(
            "[OK]  alpha-repo  {} (3 actions)",
            second.display()
        )),
        "unexpected list output:\n{text}"
    );

    let output = harness.run(&["list", "--json"]);
    assert_success(&output);
    let inspections: Value = serde_json::from_str(stdout_text(&output).trim())
        .expect("list --json emits a JSON document");
    let items = inspections.as_array().expect("inspection array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], "alpha-repo");
    assert_eq!(items[0]["path"], path_arg(&second));
    assert_eq!(items[0]["ok"], true);
    assert_eq!(items[0]["actionsCount"], 3);
    assert_eq!(items[0]["error"], Value::Null);
    assert!(items[0]["manifest"]
        .as_str()
        .expect("manifest path")
        .ends_with("eucli-run.json"));

    let output = harness.run(&["path", "alpha-repo"]);
    assert_success(&output);
    let text = stdout_text(&output);
    assert_eq!(text.trim_end(), path_arg(&second));
    assert_eq!(text.lines().count(), 1);

    let output = harness.run(&["actions", "alpha-repo"]);
    assert_success(&output);
    let lines: Vec<String> = stdout_text(&output).lines().map(str::to_string).collect();
    assert_eq!(
        lines,
        [
            "alpha: echo alpha".to_string(),
            "beta: echo beta".to_string(),
            format!("package: {JSON_RESULT_COMMAND}"),
        ]
    );

    let output = harness.run(&["actions", "alpha-repo", "--json"]);
    assert_success(&output);
    let actions: Value = serde_json::from_str(stdout_text(&output).trim())
        .expect("actions --json emits a JSON document");
    let names: Vec<&str> = actions
        .as_array()
        .expect("action array")
        .iter()
        .map(|item| item["name"].as_str().expect("action name"))
        .collect();
    assert_eq!(names, ["alpha", "beta", "package"]);

    let output = harness.run(&["unregister", "alpha-repo"]);
    assert_success(&output);
    assert_eq!(
        stdout_text(&output).trim_end(),
        format!("Unregistered alpha-repo: {}", second.display())
    );
    assert!(harness.registry_json()["repos"]
        .as_object()
        .expect("repos object")
        .is_empty());

    let output = harness.run(&["unregister", "alpha-repo"]);
    assert_exit_code(&output, 1);
    assert!(stderr_text(&output).contains("eucli-run: repository not registered"));
}

#[test]
fn run_streams_output_and_supports_every_receipt_mode() {
    let harness = Harness::new();
    let repo = harness.create_repo("demo", &hello_manifest());
    assert_success(&harness.run(&["register", "demo", &path_arg(&repo)]));

    let output = harness.run(&["run", "demo", "hello"]);
    assert_success(&output);
    assert_eq!(stdout_text(&output).trim_end(), "hello");

    let output = harness.run(&["run", "demo", "hello", "--receipt"]);
    assert_success(&output);
    let text = stdout_text(&output);
    assert_eq!(text.lines().next(), Some("hello"));
    let receipt = receipt_line(&text, DEFAULT_RECEIPT_PREFIX);
    assert_succeeded_receipt(&receipt, "demo", "hello");
    assert_eq!(receipt["data"]["result"], Value::Null);
    assert!(receipt["data"]["artifact"]
        .as_object()
        .expect("artifact object")
        .is_empty());

    let output = harness.run(&[
        "run",
        "demo",
        "hello",
        "--receipt",
        "--receipt-prefix",
        CUSTOM_RECEIPT_PREFIX,
    ]);
    assert_success(&output);
    let text = stdout_text(&output);
    assert!(text.contains(CUSTOM_RECEIPT_PREFIX));
    assert!(!text.contains(DEFAULT_RECEIPT_PREFIX));
    assert_succeeded_receipt(&receipt_line(&text, CUSTOM_RECEIPT_PREFIX), "demo", "hello");

    let output = harness.run(&["run", "demo", "package", "--json"]);
    assert_success(&output);
    let text = stdout_text(&output);
    assert_eq!(
        text.trim().lines().count(),
        1,
        "raw stdout must be suppressed"
    );
    let receipt = receipt_document(&text);
    assert_succeeded_receipt(&receipt, "demo", "package");
    assert_eq!(receipt["data"]["result"]["zipPath"], "out/app.zip");
    assert_eq!(receipt["data"]["artifact"]["path"], "out/app.zip");
    assert_eq!(receipt["data"]["artifact"]["name"], "app.zip");

    let output = harness.run(&["run", "demo", "package", "--receipt"]);
    assert_success(&output);
    let receipt = receipt_line(&stdout_text(&output), DEFAULT_RECEIPT_PREFIX);
    assert_eq!(receipt["data"]["artifact"]["name"], "app.zip");
}

#[test]
fn receipt_starts_on_a_fresh_line_after_unterminated_stdout() {
    let harness = Harness::new();
    let repo = harness.create_repo("demo", &hello_manifest());
    assert_success(&harness.run(&["register", "demo", &path_arg(&repo)]));

    let output = harness.run(&["run", "demo", "partial", "--receipt"]);
    assert_success(&output);
    let text = stdout_text(&output);
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("partial"));
    assert_succeeded_receipt(
        &receipt_line(&text, DEFAULT_RECEIPT_PREFIX),
        "demo",
        "partial",
    );
}

#[test]
fn legacy_fast_window_repository_is_discovered_and_runs_from_protocol_directory() {
    let harness = Harness::new();
    let repo = harness.root().join("legacy-app");
    let protocol_dir = repo.join(".fast-window-dev-protocol");
    fs::create_dir_all(&protocol_dir).expect("create protocol directory");
    let legacy_manifest = json!({
        "$comment": "legacy protocol dictionary",
        "runner": "node",
        "actions": {
            "helloworld": "echo helloworld",
            "package": {
                "command": JSON_RESULT_COMMAND,
                "storePackage": true,
                "artifact": {
                    "path": "zipPath",
                    "name": "manifest.archive.name",
                    "absent": "manifest.absent"
                }
            },
            "marker": { "command": MARKER_COMMAND }
        }
    });
    fs::write(
        protocol_dir.join("fast-window-dev-protocol.json"),
        legacy_manifest.to_string(),
    )
    .expect("write legacy manifest");

    let output = harness.run(&["register", "legacy", &path_arg(&repo)]);
    assert_success(&output);
    assert_eq!(
        stdout_text(&output).trim_end(),
        format!("Registered legacy -> {}", repo.display())
    );

    let output = harness.run(&["list", "--json"]);
    assert_success(&output);
    let inspections: Value = serde_json::from_str(stdout_text(&output).trim())
        .expect("list --json emits a JSON document");
    assert_eq!(inspections[0]["ok"], true);
    assert_eq!(inspections[0]["actionsCount"], 3);
    assert!(inspections[0]["manifest"]
        .as_str()
        .expect("manifest path")
        .ends_with("fast-window-dev-protocol.json"));

    let output = harness.run(&["actions", "legacy", "--json"]);
    assert_success(&output);
    let actions: Value = serde_json::from_str(stdout_text(&output).trim())
        .expect("actions --json emits a JSON document");
    let names: Vec<&str> = actions
        .as_array()
        .expect("action array")
        .iter()
        .map(|item| item["name"].as_str().expect("action name"))
        .collect();
    assert_eq!(names, ["helloworld", "marker", "package"]);

    let output = harness.run(&["run", "legacy", "package", "--json"]);
    assert_success(&output);
    let receipt = receipt_document(&stdout_text(&output));
    assert_succeeded_receipt(&receipt, "legacy", "package");
    assert_eq!(receipt["data"]["result"]["zipPath"], "out/app.zip");
    assert_eq!(receipt["data"]["artifact"]["path"], "out/app.zip");
    assert_eq!(receipt["data"]["artifact"]["name"], "app.zip");
    assert_eq!(
        receipt["data"]["artifact"]
            .as_object()
            .expect("artifact")
            .len(),
        2
    );

    let output = harness.run(&["run", "legacy", "marker"]);
    assert_success(&output);
    assert!(
        protocol_dir.join("marker.txt").is_file(),
        "action must run with the protocol directory as its cwd"
    );
    assert!(!repo.join("marker.txt").exists());

    let output = harness.run(&["run", "legacy", "helloworld", "--receipt"]);
    assert_success(&output);
    assert_eq!(stdout_text(&output).lines().next(), Some("helloworld"));
    assert_succeeded_receipt(
        &receipt_line(&stdout_text(&output), DEFAULT_RECEIPT_PREFIX),
        "legacy",
        "helloworld",
    );
}

#[test]
fn unregistered_repository_fails_with_clean_errors_and_failure_receipts() {
    let harness = Harness::new();

    let output = harness.run(&["path", "ghost"]);
    assert_exit_code(&output, 1);
    assert!(stdout_text(&output).is_empty());
    assert!(stderr_text(&output).contains("eucli-run: repository not registered: ghost"));

    let output = harness.run(&["run", "ghost", "hello"]);
    assert_exit_code(&output, 1);
    assert!(stdout_text(&output).is_empty());
    assert!(stderr_text(&output).contains("eucli-run: repository not registered: ghost"));

    let output = harness.run(&["run", "ghost", "hello", "--receipt"]);
    assert_exit_code(&output, 1);
    assert_failed_receipt(
        &receipt_line(&stdout_text(&output), DEFAULT_RECEIPT_PREFIX),
        "ghost",
        "hello",
        "repository not registered",
    );
    assert!(stderr_text(&output).contains("eucli-run: repository not registered: ghost"));

    let output = harness.run(&["run", "ghost", "hello", "--json"]);
    assert_exit_code(&output, 1);
    assert_failed_receipt(
        &receipt_document(&stdout_text(&output)),
        "ghost",
        "hello",
        "repository not registered",
    );
}

#[test]
fn undefined_action_emits_failure_receipt_in_both_machine_modes() {
    let harness = Harness::new();
    let repo = harness.create_repo("demo", &hello_manifest());
    assert_success(&harness.run(&["register", "demo", &path_arg(&repo)]));

    let output = harness.run(&["run", "demo", "nope", "--receipt"]);
    assert_exit_code(&output, 1);
    let receipt = receipt_line(&stdout_text(&output), DEFAULT_RECEIPT_PREFIX);
    assert_failed_receipt(&receipt, "demo", "nope", "action not defined");
    assert!(receipt["error"]
        .as_str()
        .expect("receipt error")
        .contains("available: fail, hello, package, partial"));

    let output = harness.run(&["run", "demo", "nope", "--json"]);
    assert_exit_code(&output, 1);
    assert_failed_receipt(
        &receipt_document(&stdout_text(&output)),
        "demo",
        "nope",
        "action not defined",
    );

    let output = harness.run(&["run", "demo", "nope"]);
    assert_exit_code(&output, 1);
    assert!(stdout_text(&output).is_empty());
    assert!(stderr_text(&output).contains("eucli-run: action not defined: nope"));
}

#[test]
fn child_exit_code_propagates_to_the_cli_exit_code() {
    let harness = Harness::new();
    let repo = harness.create_repo("demo", &hello_manifest());
    assert_success(&harness.run(&["register", "demo", &path_arg(&repo)]));

    let output = harness.run(&["run", "demo", "fail"]);
    assert_exit_code(&output, FAIL_EXIT_CODE);

    let output = harness.run(&["run", "demo", "fail", "--receipt"]);
    assert_exit_code(&output, FAIL_EXIT_CODE);
    let receipt = receipt_line(&stdout_text(&output), DEFAULT_RECEIPT_PREFIX);
    assert_eq!(receipt["status"], "failed");
    assert_eq!(receipt["exitCode"], FAIL_EXIT_CODE);
    assert_eq!(receipt["error"], "");

    let output = harness.run(&["run", "demo", "fail", "--json"]);
    assert_exit_code(&output, FAIL_EXIT_CODE);
    let receipt = receipt_document(&stdout_text(&output));
    assert_eq!(receipt["status"], "failed");
    assert_eq!(receipt["exitCode"], FAIL_EXIT_CODE);
    assert_eq!(receipt["error"], "");
}

#[test]
fn broken_registered_repository_makes_list_exit_non_zero() {
    let harness = Harness::new();
    let healthy = harness.create_repo("healthy", &hello_manifest());
    let broken = harness.create_repo("broken", &json!({ "actions": { "noop": "echo noop" } }));
    assert_success(&harness.run(&["register", "healthy", &path_arg(&healthy)]));
    assert_success(&harness.run(&["register", "broken", &path_arg(&broken)]));
    fs::remove_dir_all(&broken).expect("remove broken repository");

    let output = harness.run(&["list"]);
    assert_exit_code(&output, 1);
    let text = stdout_text(&output);
    assert!(
        text.contains("[OK]  healthy"),
        "unexpected list output:\n{text}"
    );
    assert!(
        text.contains("[ERR] broken"),
        "unexpected list output:\n{text}"
    );
    assert!(
        text.contains("repository directory does not exist"),
        "unexpected list output:\n{text}"
    );

    let output = harness.run(&["list", "--json"]);
    assert_exit_code(&output, 1);
    let inspections: Value = serde_json::from_str(stdout_text(&output).trim())
        .expect("list --json emits a JSON document");
    let items = inspections.as_array().expect("inspection array");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], "broken");
    assert_eq!(items[0]["ok"], false);
    assert_eq!(items[1]["id"], "healthy");
    assert_eq!(items[1]["ok"], true);
}

#[test]
fn register_rejects_malformed_action_dictionaries_without_writing() {
    let harness = Harness::new();
    let invalid_manifest = harness.create_repo(
        "invalid-manifest",
        &json!({ "actions": { "broken": { "command": 42 } } }),
    );

    let output = harness.run(&["register", "broken", &path_arg(&invalid_manifest)]);
    assert_exit_code(&output, 1);
    let stderr = stderr_text(&output);
    assert!(stderr.contains("eucli-run: invalid action manifest"));
    assert!(stderr.contains("command"));
    assert!(!harness.registry.exists(), "registry must not be written");

    let invalid_json = harness.root().join("invalid-json");
    fs::create_dir_all(&invalid_json).expect("create repo directory");
    fs::write(invalid_json.join("eucli-run.json"), "{ not json").expect("write bad manifest");
    let output = harness.run(&["register", "broken", &path_arg(&invalid_json)]);
    assert_exit_code(&output, 1);
    assert!(stderr_text(&output).contains("eucli-run: invalid action manifest"));
    assert!(!harness.registry.exists(), "registry must not be written");
}

#[test]
fn import_legacy_non_strict_imports_valid_entries_and_warns_about_the_rest() {
    let harness = Harness::new();
    let valid = harness.create_repo("valid", &hello_manifest());
    let missing = harness.root().join("missing");
    let legacy_file = harness.root().join("app-registry.json");
    let legacy = json!({
        "apps": {
            "valid-repo": path_arg(&valid),
            "missing-repo": path_arg(&missing),
            "bad id": path_arg(&valid)
        }
    });
    fs::write(&legacy_file, legacy.to_string()).expect("write legacy registry");

    let output = harness.run(&["import-legacy", &path_arg(&legacy_file)]);
    assert_success(&output);
    assert!(stdout_text(&output).contains("Imported 1 repository"));

    let stderr = stderr_text(&output);
    assert!(
        stderr.contains("warning: skipped missing-repo"),
        "stderr:\n{stderr}"
    );
    assert!(
        stderr.contains("warning: skipped bad id"),
        "stderr:\n{stderr}"
    );

    let registry = harness.registry_json();
    let repos = registry["repos"].as_object().expect("repos object");
    assert_eq!(repos.len(), 1);
    assert_eq!(repos["valid-repo"]["path"], path_arg(&valid));
    assert_eq!(repos["valid-repo"]["manifest"], Value::Null);

    let output = harness.run(&["run", "valid-repo", "hello"]);
    assert_success(&output);
    assert_eq!(stdout_text(&output).trim_end(), "hello");
}

#[test]
fn import_legacy_strict_mode_fails_without_writing_and_succeeds_on_clean_input() {
    let harness = Harness::new();
    let valid = harness.create_repo("valid", &hello_manifest());
    let missing = harness.root().join("missing");
    let legacy_file = harness.root().join("app-registry.json");
    let legacy = json!({
        "apps": {
            "valid-repo": path_arg(&valid),
            "missing-repo": path_arg(&missing)
        }
    });
    fs::write(&legacy_file, legacy.to_string()).expect("write legacy registry");

    let output = harness.run(&["import-legacy", &path_arg(&legacy_file), "--strict"]);
    assert_exit_code(&output, 1);
    assert!(stderr_text(&output).contains("eucli-run: repository directory does not exist"));
    assert!(!harness.registry.exists(), "registry must not be written");

    let clean_legacy = json!({ "apps": { "valid-repo": path_arg(&valid) } });
    fs::write(&legacy_file, clean_legacy.to_string()).expect("write clean legacy registry");
    let output = harness.run(&["import-legacy", &path_arg(&legacy_file), "--strict"]);
    assert_success(&output);
    assert!(stdout_text(&output).contains("Imported 1 repository"));
    assert_eq!(
        harness.registry_json()["repos"]["valid-repo"]["path"],
        path_arg(&valid)
    );
}

#[test]
fn commands_are_location_agnostic_when_run_from_an_unrelated_directory() {
    let harness = Harness::new();
    let repo = harness.create_repo("demo", &hello_manifest());
    let elsewhere = harness.root().join("temp_other_dir");
    fs::create_dir_all(&elsewhere).expect("create unrelated directory");

    let output = harness.run_in(&elsewhere, &["register", "demo", &path_arg(&repo)]);
    assert_success(&output);

    let output = harness.run_in(&elsewhere, &["path", "demo"]);
    assert_success(&output);
    assert_eq!(stdout_text(&output).trim_end(), path_arg(&repo));

    let output = harness.run_in(&elsewhere, &["run", "demo", "hello", "--json"]);
    assert_success(&output);
    assert_succeeded_receipt(&receipt_document(&stdout_text(&output)), "demo", "hello");

    let output = harness.run_in(&elsewhere, &["run", "demo", "package", "--json"]);
    assert_success(&output);
    let receipt = receipt_document(&stdout_text(&output));
    assert_eq!(receipt["data"]["artifact"]["path"], "out/app.zip");

    assert!(
        !elsewhere.join("marker.txt").exists(),
        "actions must run in the repository, not the caller directory"
    );
}

#[test]
fn portable_mode_writes_registry_next_to_executable_ignoring_legacy_config_env() {
    let portable = tempfile::tempdir().expect("create portable directory");
    let binary = copy_binary_into(portable.path());
    let expected_registry = portable.path().join("registry.json");

    let workspace = tempfile::tempdir().expect("create fixture workspace");
    let repo = workspace.path().join("demo");
    fs::create_dir_all(&repo).expect("create repo directory");
    fs::write(repo.join("eucli-run.json"), hello_manifest().to_string()).expect("write manifest");
    let decoys = workspace.path().join("decoys");

    let output = run_portable(
        &binary,
        workspace.path(),
        &decoys,
        &["register", "demo", &path_arg(&repo)],
    );
    assert_success(&output);
    assert_eq!(
        stdout_text(&output).trim_end(),
        format!("Registered demo -> {}", repo.display())
    );
    assert!(
        expected_registry.is_file(),
        "registry.json must be created next to the copied executable"
    );
    assert!(
        !decoys.exists(),
        "legacy config environment variables must be ignored"
    );

    let output = run_portable(&binary, workspace.path(), &decoys, &["list"]);
    assert_success(&output);
    let text = stdout_text(&output);
    assert!(
        text.contains(&format!("Registry: {}", expected_registry.display())),
        "unexpected list output:\n{text}"
    );
    assert!(text.contains("Repositories: 1"));

    let output = run_portable(&binary, workspace.path(), &decoys, &["path", "demo"]);
    assert_success(&output);
    assert_eq!(stdout_text(&output).trim_end(), path_arg(&repo));
    assert!(
        !decoys.exists(),
        "legacy config environment variables must be ignored"
    );

    let registry: Value = serde_json::from_str(
        &fs::read_to_string(&expected_registry).expect("read portable registry file"),
    )
    .expect("portable registry file is JSON");
    assert_eq!(registry["repos"]["demo"]["path"], path_arg(&repo));
}
