//! Command-line interface definition, argument parsing, and subcommand handlers.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use serde_json::{json, Value};

use crate::error::{EucliRunError, Result};
use crate::executor::{self, failure_receipt, format_receipt_line};
use crate::manifest;
use crate::registry;
use crate::types::{ExecOptions, ExecResult, Receipt, DEFAULT_RECEIPT_PREFIX};

/// Program name used as the prefix of every reported error.
const CLI_NAME: &str = "eucli-run";

/// Parsed top-level command line.
#[derive(Debug, Parser)]
#[command(
    name = "eucli-run",
    version,
    about = "Repository-agnostic, location-agnostic command dispatch"
)]
pub struct Cli {
    /// Registry file to use instead of the environment or platform default.
    #[arg(long, global = true, value_name = "PATH")]
    pub registry: Option<PathBuf>,

    /// Subcommand to execute.
    #[command(subcommand)]
    pub command: Commands,
}

/// Every supported subcommand.
#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Validate a repository and add or update it in the registry.
    Register {
        /// Repository id used by every other command.
        id: String,
        /// Absolute path to the repository root.
        path: PathBuf,
        /// Explicit manifest path, relative to the repository root.
        #[arg(long, value_name = "PATH")]
        manifest: Option<String>,
    },
    /// Remove a repository from the registry.
    Unregister {
        /// Repository id.
        id: String,
    },
    /// Inspect every registered repository.
    List {
        /// Emit a JSON array instead of human-readable lines.
        #[arg(long)]
        json: bool,
    },
    /// Print the absolute path of a registered repository.
    Path {
        /// Repository id.
        id: String,
    },
    /// List the actions declared by a registered repository.
    Actions {
        /// Repository id.
        id: String,
        /// Emit a JSON array instead of human-readable lines.
        #[arg(long)]
        json: bool,
    },
    /// Execute one action from a registered repository.
    Run {
        /// Repository id.
        id: String,
        /// Action name declared by the repository manifest.
        action: String,
        /// Append a machine-readable receipt line to stdout.
        #[arg(long)]
        receipt: bool,
        /// Prefix used for the receipt line.
        #[arg(long, default_value = DEFAULT_RECEIPT_PREFIX, value_name = "PREFIX")]
        receipt_prefix: String,
        /// Suppress raw stdout and emit only the receipt JSON.
        #[arg(long)]
        json: bool,
        /// Extra arguments appended to the action command.
        #[arg(last = true, value_name = "EXTRA_ARGS")]
        extra_args: Vec<String>,
    },
    /// Import a legacy `app-registry.json` file.
    ImportLegacy {
        /// Path to the legacy registry file.
        file: PathBuf,
        /// Fail without writing when any entry is invalid.
        #[arg(long)]
        strict: bool,
    },
}

/// Everything the `run` handler needs after clap has parsed the arguments.
#[derive(Debug)]
struct RunRequest {
    repo: String,
    action: String,
    receipt: bool,
    receipt_prefix: String,
    json: bool,
    extra_args: Vec<String>,
}

/// Parses CLI arguments, dispatches the requested subcommand, and returns the process exit code.
pub fn run_from_args<I, T>(args: I) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            let _ = error.print();
            return error.exit_code();
        }
    };

    match dispatch(cli) {
        Ok(exit_code) => exit_code,
        Err(error) => {
            eprintln!("{CLI_NAME}: {error}");
            1
        }
    }
}

/// Resolves the registry path once, then delegates to the matching handler.
fn dispatch(cli: Cli) -> Result<i32> {
    let registry_path = registry::resolve_registry_path(cli.registry.as_deref())?;
    match cli.command {
        Commands::Register {
            id,
            path,
            manifest,
        } => handle_register(&registry_path, id, path, manifest),
        Commands::Unregister { id } => handle_unregister(&registry_path, &id),
        Commands::List { json } => handle_list(&registry_path, json),
        Commands::Path { id } => handle_path(&registry_path, &id),
        Commands::Actions { id, json } => handle_actions(&registry_path, &id, json),
        Commands::Run {
            id,
            action,
            receipt,
            receipt_prefix,
            json,
            extra_args,
        } => handle_run(
            &registry_path,
            RunRequest {
                repo: id,
                action,
                receipt,
                receipt_prefix,
                json,
                extra_args,
            },
        ),
        Commands::ImportLegacy { file, strict } => {
            handle_import_legacy(&registry_path, &file, strict)
        }
    }
}

/// Validates and records a repository, reporting whether it was created or updated.
fn handle_register(
    registry_path: &Path,
    id: String,
    path: PathBuf,
    explicit_manifest: Option<String>,
) -> Result<i32> {
    let outcome =
        registry::register_repo(registry_path, &id, &path, explicit_manifest.as_deref())?;
    match outcome.previous_path {
        Some(previous) => println!(
            "Updated {}: {} -> {}",
            outcome.id,
            previous,
            outcome.path.display()
        ),
        None => println!("Registered {} -> {}", outcome.id, outcome.path.display()),
    }
    Ok(0)
}

/// Removes a repository from the registry.
fn handle_unregister(registry_path: &Path, id: &str) -> Result<i32> {
    let removed = registry::unregister_repo(registry_path, id)?;
    println!("Unregistered {id}: {}", removed.path);
    Ok(0)
}

/// Inspects every registered repository, failing when any of them is broken.
fn handle_list(registry_path: &Path, json: bool) -> Result<i32> {
    let inspections = registry::inspect_all_repos(registry_path)?;

    if json {
        print_json(&inspections, true)?;
    } else {
        println!("Registry: {}", registry_path.display());
        println!("Repositories: {}", inspections.len());
        for inspection in &inspections {
            if inspection.ok {
                println!(
                    "[OK]  {}  {} ({} actions)",
                    inspection.id, inspection.path, inspection.actions_count
                );
            } else {
                let reason = inspection
                    .error
                    .as_deref()
                    .unwrap_or("inspection failed without a reason");
                println!("[ERR] {}  {}", inspection.id, reason);
            }
        }
    }

    Ok(if inspections.iter().all(|inspection| inspection.ok) {
        0
    } else {
        1
    })
}

/// Prints only the resolved repository root path.
fn handle_path(registry_path: &Path, id: &str) -> Result<i32> {
    let resolved = registry::resolve_repo(registry_path, id)?;
    println!("{}", resolved.root_dir.display());
    Ok(0)
}

/// Lists the action names declared by a repository, sorted by name.
fn handle_actions(registry_path: &Path, id: &str, json: bool) -> Result<i32> {
    let resolved = registry::resolve_repo(registry_path, id)?;
    let manifest = manifest::load_manifest(&resolved.manifest_path)?;

    if json {
        let actions: Vec<Value> = manifest
            .actions
            .iter()
            .map(|(name, action)| {
                json!({ "name": name.as_str(), "command": action.command.as_str() })
            })
            .collect();
        print_json(&actions, true)?;
    } else {
        for (name, action) in &manifest.actions {
            println!("{name}: {}", action.command);
        }
    }
    Ok(0)
}

/// Resolves, loads, and executes one action, emitting receipts in the requested shape.
fn handle_run(registry_path: &Path, request: RunRequest) -> Result<i32> {
    let resolved = match registry::resolve_repo(registry_path, &request.repo) {
        Ok(resolved) => resolved,
        Err(error) => return emit_run_failure(&request, error),
    };

    let manifest = match manifest::load_manifest(&resolved.manifest_path) {
        Ok(manifest) => manifest,
        Err(error) => return emit_run_failure(&request, error),
    };

    let Some(action) = manifest.actions.get(&request.action) else {
        let available = manifest
            .actions
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        return emit_run_failure(
            &request,
            EucliRunError::ActionNotFound {
                action: request.action.clone(),
                available,
            },
        );
    };

    let options = ExecOptions {
        stream_stdout: !request.json,
        stream_stderr: true,
        extra_args: request.extra_args.clone(),
    };
    match executor::execute_action(&request.repo, &request.action, action, &options) {
        Ok(outcome) => emit_execution_outcome(&request, &outcome),
        Err(error) => emit_run_failure(&request, error),
    }
}

/// Writes the execution result in the requested output mode and maps it to an exit code.
fn emit_execution_outcome(request: &RunRequest, outcome: &ExecResult) -> Result<i32> {
    if request.json {
        print_json(&outcome.receipt, false)?;
    } else if request.receipt {
        if !outcome.raw_stdout_was_empty && !outcome.raw_stdout_ended_with_newline {
            println!();
        }
        print_receipt_line(&request.receipt_prefix, &outcome.receipt)?;
    }

    let exit_code = outcome
        .receipt
        .exit_code
        .filter(|&code| code != 0)
        .unwrap_or(1);
    Ok(if outcome.receipt.status == "succeeded" {
        0
    } else {
        exit_code
    })
}

/// Reports a pre-execution failure and returns the standard failure exit code.
fn emit_run_failure(request: &RunRequest, error: EucliRunError) -> Result<i32> {
    let receipt = failure_receipt(&request.repo, &request.action, error.to_string());
    if request.json {
        print_json(&receipt, false)?;
    } else {
        if request.receipt {
            print_receipt_line(&request.receipt_prefix, &receipt)?;
        }
        eprintln!("{CLI_NAME}: {error}");
    }
    Ok(1)
}

/// Imports a legacy app registry, reporting imported and skipped entries.
fn handle_import_legacy(registry_path: &Path, legacy_file: &Path, strict: bool) -> Result<i32> {
    let summary = registry::import_legacy_registry(registry_path, legacy_file, strict)?;
    let noun = if summary.imported.len() == 1 {
        "repository"
    } else {
        "repositories"
    };
    println!("Imported {} {noun}", summary.imported.len());
    for (id, message) in &summary.skipped {
        eprintln!("{CLI_NAME}: warning: skipped {id}: {message}");
    }
    Ok(0)
}

/// Serializes `value` to stdout as JSON, pretty-printed when requested.
fn print_json<T: serde::Serialize>(value: &T, pretty: bool) -> Result<()> {
    let text = if pretty {
        serde_json::to_string_pretty(value)
    } else {
        serde_json::to_string(value)
    }
    .map_err(|error| {
        EucliRunError::ExecutionFailed(format!("failed to serialize JSON output: {error}"))
    })?;
    println!("{text}");
    Ok(())
}

/// Writes a formatted receipt line to stdout.
fn print_receipt_line(prefix: &str, receipt: &Receipt) -> Result<()> {
    print!("{}", format_receipt_line(prefix, receipt)?);
    Ok(())
}
