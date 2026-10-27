#Requires -Version 5.1
<#
.SYNOPSIS
Preview or remove allowlisted MuMuNovel generated files on Windows.
.EXAMPLE
.\cleanup-project.ps1
.EXAMPLE
.\cleanup-project.ps1 -RustCache Incremental -ListAll
.EXAMPLE
.\cleanup-project.ps1 -Apply -RustCache All -KeepDays 14
#>
[CmdletBinding(SupportsShouldProcess = $true, ConfirmImpact = 'Medium')]
param(
    [switch]$Apply,
    [ValidateSet('None', 'Incremental', 'All')]
    [string]$RustCache = 'None',
    [ValidateRange(0, 36500)]
    [int]$KeepDays = 14,
    [switch]$GitToolCache,
    [switch]$ListAll
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$projectRoot = [System.IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\', '/')
$projectPrefix = $projectRoot + [System.IO.Path]::DirectorySeparatorChar
$cutoffUtc = [DateTime]::UtcNow.AddDays(-$KeepDays)
$candidates = [System.Collections.Generic.List[object]]::new()
$seenPaths = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
$trackedPaths = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
$scanStats = @{ Links = 0; Tracked = 0; Recent = 0; Preserved = 0 }

function Get-SafeItem {
    param([string]$Path)

    $absolute = [System.IO.Path]::GetFullPath($Path)
    if (-not $absolute.StartsWith($projectPrefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Path is not a child of the project: $absolute"
    }
    # Check the full ancestor chain; a nested junction must never escape the root.
    $current = $absolute
    while ($true) {
        if (Test-Path -LiteralPath $current) {
            $item = Get-Item -LiteralPath $current -Force
            if (($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                return $null
            }
        }
        if ($current.Equals($projectRoot, [StringComparison]::OrdinalIgnoreCase)) { break }
        $current = [System.IO.Path]::GetDirectoryName($current)
    }
    if (Test-Path -LiteralPath $absolute) {
        return Get-Item -LiteralPath $absolute -Force
    }
    return $null
}

function Add-CleanupFile {
    param([System.IO.FileInfo]$File, [string]$Category, [bool]$UseRetention)

    if (-not $seenPaths.Add($File.FullName)) { return }
    $relative = $File.FullName.Substring($projectPrefix.Length).Replace('\', '/')
    if ($trackedPaths.Contains($relative)) { $scanStats.Tracked++; return }
    if ($relative -eq 'tmp/smoke/tmp_strangler_gateway_smoke_latest.json') {
        $scanStats.Preserved++
        return
    }
    if ($UseRetention -and $File.LastWriteTimeUtc -ge $cutoffUtc) {
        $scanStats.Recent++
        return
    }
    $candidates.Add([pscustomobject]@{
        Path = $File.FullName
        RelativePath = $relative
        Category = $Category
        Bytes = [long]$File.Length
        ModifiedUtc = $File.LastWriteTimeUtc
        UseRetention = $UseRetention
    })
}

function Add-CleanupTree {
    param([string]$RelativePath, [string]$Category, [bool]$UseRetention = $false)

    $target = Join-Path $projectRoot $RelativePath
    if (-not (Test-Path -LiteralPath $target)) { return }
    $first = Get-SafeItem $target
    if ($null -eq $first) { $scanStats.Links++; return }
    if (-not $first.PSIsContainer) {
        Add-CleanupFile $first $Category $UseRetention
        return
    }
    if (Test-Path -LiteralPath (Join-Path $first.FullName '.git')) {
        Write-Warning ('Skipped nested repository/worktree: ' + $first.FullName)
        return
    }
    $pending = [System.Collections.Generic.Stack[string]]::new()
    $pending.Push($first.FullName)
    while ($pending.Count -gt 0) {
        foreach ($entry in Get-ChildItem -LiteralPath ($pending.Pop()) -Force) {
            if (($entry.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                $scanStats.Links++
            } elseif ($entry.Name -eq '.git' -or ($entry.PSIsContainer -and
                (Test-Path -LiteralPath (Join-Path $entry.FullName '.git')))) {
                Write-Warning ('Skipped nested repository/worktree: ' + $entry.FullName)
            } elseif ($entry.PSIsContainer) {
                $pending.Push($entry.FullName)
            } else {
                Add-CleanupFile $entry $Category $UseRetention
            }
        }
    }
}

function Add-PythonCaches {
    param([string]$RelativePath)

    $first = Get-SafeItem (Join-Path $projectRoot $RelativePath)
    if ($null -eq $first -or -not $first.PSIsContainer) { return }
    $pending = [System.Collections.Generic.Stack[string]]::new()
    $pending.Push($first.FullName)
    while ($pending.Count -gt 0) {
        foreach ($entry in Get-ChildItem -LiteralPath ($pending.Pop()) -Directory -Force) {
            if (($entry.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
                $scanStats.Links++
            } elseif ($entry.Name -eq '__pycache__') {
                Add-CleanupTree ($entry.FullName.Substring($projectPrefix.Length)) 'Python cache'
            } elseif ($entry.Name -notin @('.git', '.venv', 'venv', 'node_modules') -and
                -not (Test-Path -LiteralPath (Join-Path $entry.FullName '.git'))) {
                $pending.Push($entry.FullName)
            }
        }
    }
}

function Invoke-ReadOnlyGit {
    param([string]$GitExecutable, [string]$Arguments)

    # Decode Git's NUL-separated UTF-8 paths independently of the Windows code page.
    $startInfo = [System.Diagnostics.ProcessStartInfo]::new()
    $startInfo.FileName = $GitExecutable
    $startInfo.Arguments = '--no-optional-locks -C "' + $projectRoot + '" ' + $Arguments
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $true
    $startInfo.RedirectStandardOutput = $true
    $startInfo.RedirectStandardError = $true
    $startInfo.StandardOutputEncoding = [System.Text.UTF8Encoding]::new($false)
    $startInfo.StandardErrorEncoding = [System.Text.UTF8Encoding]::new($false)
    $process = [System.Diagnostics.Process]::new()
    $process.StartInfo = $startInfo
    try {
        [void]$process.Start()
        $errorTask = $process.StandardError.ReadToEndAsync()
        $output = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) {
            throw ('Cannot read Git metadata; cleanup was refused. ' + $errorTask.Result)
        }
        return $output
    } finally {
        $process.Dispose()
    }
}

function Get-TrackedPaths {
    param([string]$GitExecutable)

    $output = Invoke-ReadOnlyGit $GitExecutable 'ls-files -z'
    foreach ($path in $output.Split([char]0)) {
        if ($path) { [void]$trackedPaths.Add($path) }
    }
}

function Get-RustBlockers {
    # Deliberately conservative: build processes in other projects also block Rust cleanup.
    @(Get-Process -Name cargo, rustc, rustdoc, cl, link, rust-lld, mumu_novel_backend, mumu-novel-backend, server `
        -ErrorAction SilentlyContinue)
}

try {
    if (-not (Test-Path -LiteralPath (Join-Path $projectRoot 'backend-rs/Cargo.toml')) -or
        -not (Test-Path -LiteralPath (Join-Path $projectRoot 'frontend/package.json')) -or
        -not (Test-Path -LiteralPath (Join-Path $projectRoot '.git') -PathType Container)) {
        throw 'Place this script in the primary MuMuNovel checkout. Project markers are missing.'
    }
    # Use an executable rather than the Docker-backed PowerShell git function.
    $gitCommand = Get-Command git.exe -CommandType Application -ErrorAction SilentlyContinue |
        Where-Object { $_.Source -notmatch 'git-docker' } | Select-Object -First 1
    if ($null -eq $gitCommand) { throw 'Native Git for Windows is required.' }
    $gitExecutable = $gitCommand.Source
    $gitRoot = (Invoke-ReadOnlyGit $gitExecutable 'rev-parse --show-toplevel').Trim()
    if (-not [System.IO.Path]::GetFullPath($gitRoot).TrimEnd('\', '/').Equals(
            $projectRoot, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Git root does not match the script directory.'
    }
    if ($null -eq (Get-SafeItem (Join-Path $projectRoot '.git'))) {
        throw 'A linked Git directory is not supported.'
    }
    Get-TrackedPaths $gitExecutable

    foreach ($cache in @(
        '.pytest_cache', 'backend/.pytest_cache', 'frontend/.pytest_cache',
        'backend/.mypy_cache', 'backend/.ruff_cache',
        'frontend/node_modules/.vite', 'frontend/node_modules/.cache',
        'backend/__pycache__'
    )) { Add-CleanupTree $cache 'Generated cache' }
    foreach ($source in @(
        'backend/tests', 'backend/migrator_app', 'backend/alembic', 'backend/tools', 'backend/scripts'
    )) { Add-PythonCaches $source }
    foreach ($report in @(
        'frontend/test-results', 'frontend/playwright-report', 'test-results',
        '.playwright-mcp', 'e2e-diagnostics', 'tmp/smoke'
    )) { Add-CleanupTree $report 'Old test output' $true }
    foreach ($log in @(
        'backend/runtime-8003-live.log', 'backend/runtime-8003-live.err.log',
        'backend/runtime-8003.log', 'backend/tmp-playwright-backend.err.log',
        'backend/tmp-playwright-backend.out.log', 'cargo-check-timestamps.log',
        'cargo-errors-short.log', 'tmp-rust-test-output.log',
        'tmp_missing_path_refs.txt', 'tmp_outline_test_block.txt', 'backend/test_results.txt'
    )) { Add-CleanupTree $log 'Old diagnostic file' $true }

    if ($RustCache -ne 'None') {
        $blockers = @(Get-RustBlockers)
        if ($blockers.Count -gt 0) {
            throw ('Close build/backend processes before Rust cleanup: ' +
                (($blockers | ForEach-Object { '{0}({1})' -f $_.ProcessName, $_.Id }) -join ', '))
        }
        if ($RustCache -eq 'Incremental') {
            Add-CleanupTree 'backend-rs/target/debug/incremental' 'Rust incremental'
            Add-CleanupTree 'backend-rs/target/release/incremental' 'Rust incremental'
        } else {
            Add-CleanupTree 'backend-rs/target' 'Rust build cache'
            Add-CleanupTree 'backend-rs/target-codex-chapter-retry' 'Rust build cache'
        }
    }
    if ($GitToolCache) { Add-CleanupTree '.git/cursor/crepe' 'Cursor index cache' }

    Write-Host ('Project: ' + $projectRoot)
    Write-Host ('Mode: ' + $(if ($Apply) { 'APPLY' } else { 'PREVIEW (no files will be removed)' }))
    Write-Host ('Retention: {0} days for test output and diagnostic files.' -f $KeepDays)
    foreach ($group in $candidates | Group-Object Category) {
        $bytes = ($group.Group | Measure-Object Bytes -Sum).Sum
        Write-Host ('  {0,-23} {1,7} files {2,10:N2} MiB' -f $group.Name, $group.Count, ($bytes / 1MB))
    }
    $totalBytes = [long]0
    foreach ($candidate in $candidates) { $totalBytes += $candidate.Bytes }
    Write-Host ('Total: {0} files, {1:N2} MiB (logical size).' -f $candidates.Count, ($totalBytes / 1MB))
    Write-Host ('Skipped: {0} tracked files, {1} recent files, {2} links, {3} preserved results.' -f
        $scanStats.Tracked, $scanStats.Recent, $scanStats.Links, $scanStats.Preserved)
    $display = $candidates | Sort-Object Bytes -Descending
    if (-not $ListAll) { $display = $display | Select-Object -First 20 }
    foreach ($candidate in $display) {
        Write-Host ('  {0,10:N2} MiB  {1}' -f ($candidate.Bytes / 1MB), $candidate.RelativePath)
    }
    if (-not $ListAll -and $candidates.Count -gt 20) { Write-Host 'Use -ListAll to show every candidate.' }
    if (-not $Apply) {
        Write-Host 'Preview complete. Add -Apply to execute the same selection; add -WhatIf for a dry run.'
        exit 0
    }

    # Re-read the index before mutation in case files were staged during inventory.
    $trackedPaths.Clear()
    Get-TrackedPaths $gitExecutable
    if ($RustCache -ne 'None' -and @(Get-RustBlockers).Count -gt 0) {
        throw 'A build/backend process started during inventory. Cleanup was refused.'
    }
    $removed = 0
    $removedBytes = [long]0
    $failed = 0
    $changed = 0
    foreach ($candidate in $candidates) {
        try {
            $file = Get-SafeItem $candidate.Path
            if ($null -eq $file -or $file.PSIsContainer -or
                $trackedPaths.Contains($candidate.RelativePath) -or
                $file.Length -ne $candidate.Bytes -or
                $file.LastWriteTimeUtc -ne $candidate.ModifiedUtc -or
                ($candidate.UseRetention -and $file.LastWriteTimeUtc -ge $cutoffUtc)) {
                $changed++
                continue
            }
            if ($PSCmdlet.ShouldProcess($candidate.Path, 'Permanently remove generated file')) {
                # Refuse files currently held open by a server, editor, or another tool.
                $handle = [System.IO.File]::Open($file.FullName, [System.IO.FileMode]::Open,
                    [System.IO.FileAccess]::Read, [System.IO.FileShare]::None)
                $handle.Dispose()
                # Delete leaf files only. No recursive delete, permission changes, or process termination.
                Remove-Item -LiteralPath $file.FullName -Force -ErrorAction Stop
                $removed++
                $removedBytes += $candidate.Bytes
            }
        } catch {
            $failed++
            Write-Warning ('Skipped {0}: {1}' -f $candidate.RelativePath, $_.Exception.Message)
        }
    }
    Write-Host ('Removed: {0} files, {1:N2} MiB. Changed/protected: {2}. Failed/in use: {3}.' -f
        $removed, ($removedBytes / 1MB), $changed, $failed)
    Write-Host 'Empty directories are retained. Deleted files do not go to the Recycle Bin.'
    if ($failed -gt 0) { exit 1 }
    exit 0
} catch {
    Write-Error $_ -ErrorAction Continue
    exit 1
}
