# eucli-run

`eucli-run` is a standalone, single-binary Rust CLI for **repository-agnostic, location-agnostic repository registration and command dispatch**.

Repositories only keep a declarative JSON action dictionary — no per-repo runtime scripts. Register a repository once, then execute its actions from any working directory.

## Installation

```sh
cargo install --path .
```

The installed binary is `eucli-run` (`eucli-run.exe` on Windows).

## Configuration

The registry file is resolved with the following priority (highest first):

1. Global flag `--registry <PATH>`
2. Environment variable `EUCLI_RUN_REGISTRY` (when set and non-empty)
3. `<config_dir>/registry.json`, where `<config_dir>` is `EUCLI_RUN_CONFIG_DIR` (when set and non-empty), otherwise the platform config directory joined with `eucli-run` (e.g. `%APPDATA%\eucli-run` on Windows, `~/.config/eucli-run` on Unix).

```powershell
# Example: keep the registry next to a project
$env:EUCLI_RUN_CONFIG_DIR = "E:\eucli-project\.state"
eucli-run list
```

### Registry format (`registry.json`, v1)

```json
{
  "version": 1,
  "repos": {
    "ai-draw": {
      "path": "E:\\eucli-project\\ai-draw",
      "manifest": null
    }
  }
}
```

Repository ids are limited to ASCII letters, digits, `.`, `_`, and `-`.

## Manifest discovery & schema

For a registered repository root `<repo_root>`, the action manifest is discovered in this order:

1. The explicit `--manifest` override recorded at registration (resolved relative to `<repo_root>` when not absolute)
2. `<repo_root>/eucli-run.json`
3. `<repo_root>/.eucli-run/actions.json`
4. `<repo_root>/.fast-window-dev-protocol/fast-window-dev-protocol.json` (legacy FastWindow compatibility)

The parent directory of the discovered manifest is the base for relative `cwd` values. For legacy FastWindow repositories that base is `<repo_root>/.fast-window-dev-protocol`.

```json
{
  "$comment": "unknown keys are ignored",
  "runner": "ignored legacy field",
  "cwd": ".",
  "actions": {
    "helloworld": "echo helloworld",
    "package": {
      "command": "node ../scripts/package-app.mjs",
      "cwd": ".",
      "env": { "NODE_ENV": "production" },
      "artifact": {
        "path": "zipPath",
        "name": "manifest.archive.name",
        "sha256": "sha256"
      }
    }
  }
}
```

- `actions` entries are either a command string or an object with `command`, `cwd`, `env`, and `artifact`.
- `artifact` maps receipt field names to **dotted paths** inside the JSON printed by the command's stdout; only string leaves are recorded.
- Unknown top-level keys (such as `$comment`, `runner`) and unknown action keys (such as `storePackage`) are ignored.

## Commands

| Command | Description |
| --- | --- |
| `eucli-run register <ID> <PATH> [--manifest <PATH>]` | Validate the id, absolute path, and manifest (including every action), then add or update the repository. Prints `Registered <id> -> <path>` or `Updated <id>: <old> -> <new>`. |
| `eucli-run unregister <ID>` | Remove a repository from the registry. |
| `eucli-run list [--json]` | Inspect every repository in sorted order. Text mode prints the registry path, the count, and `[OK]  <id>  <path> (<n> actions)` / `[ERR] <id>  <error>` lines. Exits `1` when any repository is broken. |
| `eucli-run path <ID>` | Print only the absolute repository path. |
| `eucli-run actions <ID> [--json]` | List sorted action names with their commands. |
| `eucli-run run <ID> <ACTION> [--receipt] [--receipt-prefix <PREFIX>] [--json] [-- <EXTRA_ARGS>...]` | Execute an action. Extra arguments after `--` are appended to the command. |
| `eucli-run import-legacy <FILE> [--strict]` | Import a legacy `{ "apps": { "<id>": "<abs_path>" } }` registry. Without `--strict`, invalid entries are skipped with warnings; with `--strict`, any invalid entry aborts the import without writing. |

### Run output modes

| Flags | stdout | stderr |
| --- | --- | --- |
| *(none)* | action stdout, streamed live | action stderr, streamed live |
| `--receipt` | action stdout, then `<PREFIX><receipt json>\n` | action stderr, streamed live |
| `--json` | only `<compact receipt json>\n` (raw stdout suppressed) | action stderr, streamed live |

Pre-execution failures (unregistered repository, missing manifest, undefined action) still emit a failure receipt in `--receipt` / `--json` mode and exit `1`.

Exit codes: `0` on success; the child command's non-zero exit code when it failed; `1` for pre-execution errors or non-zero codes reported as `0`.

## Receipt contract (version 1)

```json
{
  "contractVersion": 1,
  "repo": "ai-draw",
  "action": "package",
  "status": "succeeded",
  "exitCode": 0,
  "error": "",
  "data": {
    "result": { "zipPath": "out/app.zip" },
    "artifact": { "path": "out/app.zip" }
  }
}
```

- `status` is `"succeeded"` when the command exited `0`, otherwise `"failed"`.
- `exitCode` is `null` when the action never spawned (pre-execution failure).
- `error` carries `eucli-run`'s own error message; it is `""` when the command ran (even if it exited non-zero).
- `data.result` is the command's trimmed stdout parsed as JSON, or `null` when it is not valid JSON.
- `data.artifact` contains the string values projected through the action's `artifact` map.
- Receipt lines use the prefix `EUCLI-RUN-RECEIPT: ` by default and always start on a fresh line.

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

Architecture details live in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).
