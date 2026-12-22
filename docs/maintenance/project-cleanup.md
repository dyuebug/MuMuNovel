# Windows project cleanup

> Keep the PostgreSQL volume, environment files and `backend-rs/data/runtime/` snapshots outside disposable outputs. Refer to the [backup procedure](../09-部署指南.md) before upgrading.


`cleanup-project.ps1` inventories a fixed allowlist of generated MuMuNovel files.
It supports Windows PowerShell 5.1 and PowerShell 7. Run it from any working
directory; it always targets the primary checkout containing the script.

## Preview

Double-click `cleanup-project.bat` to preview and keep the console open, or run:

```powershell
.\cleanup-project.bat
.\cleanup-project.bat -RustCache Incremental -ListAll
.\cleanup-project.bat -RustCache All -GitToolCache
```

Preview is the default and does not delete files or write reports. Native Git for
Windows must be installed. The Docker-backed PowerShell `git` function is not used.

## Execute

After reviewing the matching preview, add `-Apply`:

```powershell
# Python/Vite caches and old test/diagnostic output; retain Rust build artifacts.
.\cleanup-project.bat -Apply

# Also remove Rust incremental caches.
.\cleanup-project.bat -Apply -RustCache Incremental

# Remove the allowlisted Rust target directories and Cursor index cache.
.\cleanup-project.bat -Apply -RustCache All -GitToolCache

# Show individual removal operations without deleting anything.
.\cleanup-project.bat -Apply -RustCache All -WhatIf
```

Deletion is permanent, bypasses the Recycle Bin, and does not create backups.
The selected caches can be regenerated, but subsequent builds may take longer.
Empty directories are retained. The script does not require administrator rights.

## Selection and retention

| Selection | Behavior |
| --- | --- |
| Python caches | Remove untracked files from the fixed pytest/mypy/ruff cache locations and `__pycache__` under backend code roots. |
| Vite caches | Remove untracked files under `frontend/node_modules/.vite` and `.cache`; keep installed dependencies. Stop Vite before execution. |
| Test output | Select files older than `-KeepDays` in Playwright output, `.playwright-mcp`, `e2e-diagnostics`, and `tmp/smoke`. |
| Diagnostic files | Select older files from the explicit root/backend filename list in the script. |
| `-RustCache None` | Default; keep Rust build artifacts. |
| `-RustCache Incremental` | Select `backend-rs/target/debug/incremental` and `release/incremental`. |
| `-RustCache All` | Select `backend-rs/target` and `backend-rs/target-codex-chapter-retry`. |
| `-GitToolCache` | Select only `.git/cursor/crepe`, a regenerable Cursor search index. Close Cursor before execution. |

`-KeepDays` defaults to 14, uses UTC last-write times, and applies only to test
output and diagnostic files. Generated caches have no age filter. For example:

```powershell
.\cleanup-project.bat -KeepDays 30 -ListAll
.\cleanup-project.bat -KeepDays 30 -Apply
```

Retention is per file, so a report can become incomplete after its older files are
removed. `-KeepDays 0` selects all output files older than the current scan time.
The canonical latest smoke result,
`tmp/smoke/tmp_strangler_gateway_smoke_latest.json`, is always preserved. Archive
other needed evidence outside the cleanup locations before applying the selection.

## Protection boundaries

- Git-tracked files are excluded, including modified files and newly staged files.
  Files are checked again against the index immediately before execution.
- Directory junctions and symbolic links are skipped. Candidate paths and all
  ancestors are checked against the project root before deletion.
- Rust cleanup refuses to run while a detected Rust build, linker, or backend
  process is present, including matching processes belonging to other projects.
- Changed files and files that cannot be opened exclusively are skipped. This is
  a point-in-time check: stop relevant tools to avoid concurrent recreation.
- Access failures are reported; the script does not change permissions or stop
  processes. A partial cleanup with removal failures returns exit code 1.

These locations are outside the allowlist: databases, runtime data, model files,
`backups`, `backend/static`, installed dependencies, `.codex-tmp` and its worktree,
`.trellis`, `plan`, profiling evidence, application/Nginx logs, Git objects/refs,
Git lock files, bundle backups, and `.git/codex-temp` snapshots. Existing worktree
branches and commits are untouched. No `git clean`, `git gc`, Docker prune, or
database commands are executed.

Use a separate reviewed maintenance operation for old worktrees, model
deduplication, log rotation, and Git recovery files.
