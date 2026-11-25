# Legacy Snapshot Scope

## Snapshot Origin

- Origin path: `E:\eucli-project\fast-window-series\fast-window-dev-space\fast-window\.fast-window-dev-protocol`
- Snapshot date: 2026-11-25
- This is a verbatim copy. Machine-local and generated artifacts (`.env`, `.env.local`, `app-registry.json`, `dist/`) are intentionally excluded and were not present in the source snapshot.

## Files In `eucli-run` Scope

The following legacy files define the behavior that `eucli-run-cli` replaces:

- `fast-window-dev-tool.mjs` — central registration and dispatch entrypoints (`--register`, `--list`, action dispatch; central protocol directory resolution).
- `modules/fast-window-dev-app-registry.mjs` — registry file model, app protocol inspection, registration, and resolution.
- `modules/fast-window-dev-cli-args.mjs` — CLI argument parsing.
- `modules/fast-window-dev-dispatch.mjs` — action dispatch through the per-app tool, receipt collection, and receipt validation.
- `app-template/fast-window-dev-tool.mjs` — action execution, JSON output parsing, dotted-path artifact extraction, and receipt generation. Excludes `storePackage` store-package building, which belongs to `eucli-release`.
- `fast-window-dev-receipt-contract.md` — receipt contract version 1.

## Retained For Test Parity

The remaining release/store modules are kept intact only so all 66 legacy tests remain runnable verbatim until legacy retirement:

- `modules/fast-window-dev-app-manifest.mjs`
- `modules/fast-window-dev-dependency-parity.mjs`
- `modules/fast-window-dev-release.mjs`
- `modules/fast-window-dev-store-catalog.mjs`
- `modules/fast-window-dev-store-common.mjs`
- `modules/fast-window-dev-store-remote.mjs`
- `modules/fast-window-dev-template-check.mjs`
- `modules/fast-window-dev-unpublish.mjs`
- `modules/fast-window-dev-verify.mjs`
- `modules/github-release-assets.mjs`
- `app-template/README.md` and `app-template/fast-window-dev-protocol.json` (fixtures and documentation required by the tests)
- `README.md`, `.gitignore`, and `tests/` (six test files, 66 tests)

Verification from the repository root:

```powershell
node --test legacy/tests/*.test.mjs
```
