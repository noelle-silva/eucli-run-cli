# T01 — Legacy Protocol Baseline Migration (`eucli-run-cli`)

## Objective
Perform a verbatim baseline migration of the existing `.fast-window-dev-protocol` JS codebase into `legacy/` inside this repository so the historical reference and full test suite are preserved in git before Rustification begins.

## Source Directory
`E:\eucli-project\fast-window-series\fast-window-dev-space\fast-window\.fast-window-dev-protocol`

## Deliverables

1. Copy the following files and subdirectories verbatim into `legacy/` (preserving relative directory structure):
   - `legacy/fast-window-dev-tool.mjs`
   - `legacy/fast-window-dev-receipt-contract.md`
   - `legacy/README.md`
   - `legacy/.gitignore`
   - `legacy/app-template/` (all files inside)
   - `legacy/modules/` (all files inside)
   - `legacy/tests/` (all files inside)
   - **DO NOT** copy any `.env`, `.env.local`, `app-registry.json`, or `dist/` artifacts if any exist.

2. Create `legacy/SCOPE.md` documenting:
   - The origin path and date of this verbatim snapshot.
   - Which legacy files correspond to **`eucli-run`**'s scope:
     - `fast-window-dev-tool.mjs` (central registration & dispatch entrypoints)
     - `modules/fast-window-dev-app-registry.mjs`
     - `modules/fast-window-dev-cli-args.mjs`
     - `modules/fast-window-dev-dispatch.mjs`
     - `app-template/fast-window-dev-tool.mjs` (action execution, JSON parsing, artifact extraction, receipt generation — excluding `storePackage` which belongs to `eucli-release`)
     - `fast-window-dev-receipt-contract.md`
   - Note that the remaining release/store modules are kept intact only so all 66 legacy tests remain runnable verbatim until legacy retirement.

## Verification
Run from repository root:
```powershell
node --test legacy/tests/*.test.mjs
```
All 66 tests MUST pass (`fail 0`).

## Git Commit
Stage `legacy/` and commit on the current branch with message:
`chore: migrate legacy fast-window-dev-protocol baseline`
