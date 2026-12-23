# Loading this file only defines functions. It never builds or deploys.
function Get-BuildContentHash {
    param([string[]]$Lines)

    $algorithm = [System.Security.Cryptography.SHA256]::Create()
    try {
        $bytes = [System.Text.Encoding]::UTF8.GetBytes(($Lines -join "`n"))
        return ([BitConverter]::ToString($algorithm.ComputeHash($bytes))).Replace('-', '').ToLowerInvariant()
    }
    finally {
        $algorithm.Dispose()
    }
}

function Get-BuildDirectoryHash {
    param(
        [Parameter(Mandatory = $true)][string]$Directory,
        [string[]]$ExcludedDirectories = @(),
        [string[]]$ExcludedFiles = @()
    )

    if (-not (Test-Path -LiteralPath $Directory -PathType Container)) {
        return $null
    }

    $root = [System.IO.Path]::GetFullPath($Directory).TrimEnd('\', '/')
    $pending = New-Object 'System.Collections.Generic.Stack[string]'
    $pending.Push($root)
    $entries = New-Object 'System.Collections.Generic.List[string]'
    while ($pending.Count -gt 0) {
        $current = $pending.Pop()
        foreach ($file in (Get-ChildItem -LiteralPath $current -File -Force)) {
            $excluded = $false
            foreach ($pattern in $ExcludedFiles) {
                if ($file.Name -like $pattern) { $excluded = $true; break }
            }
            if ($excluded) { continue }
            $relative = $file.FullName.Substring($root.Length + 1).Replace('\', '/')
            $entries.Add("$relative=$((Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash)")
        }
        foreach ($child in (Get-ChildItem -LiteralPath $current -Directory -Force)) {
            if ($current -ne $root -or $child.Name -notin $ExcludedDirectories) {
                $pending.Push($child.FullName)
            }
        }
    }

    return Get-BuildContentHash -Lines @($entries | Sort-Object)
}

function Get-FrontendBuildSnapshot {
    param(
        [Parameter(Mandatory = $true)][string]$FrontendDirectory,
        [Parameter(Mandatory = $true)][string]$OutputDirectory
    )

    $sourceHash = Get-BuildDirectoryHash -Directory $FrontendDirectory -ExcludedDirectories @(
        'node_modules', '.git', 'dist', 'build', 'coverage', 'playwright-report',
        'test-results', '.vite', '.cache'
    ) -ExcludedFiles @('*.tsbuildinfo', '*.log')
    if ($null -eq $sourceHash) {
        throw "Frontend directory not found at $FrontendDirectory"
    }

    # Cache environment digests only, without persisting environment values.
    $environment = @(Get-ChildItem Env: | Where-Object {
        $_.Name -like 'VITE_*' -or $_.Name -in @('NODE_ENV', 'BUNDLE_REPORT')
    } | Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" })
    # vite.config.ts also loads production environment files from the repo root.
    $rootEnvironment = @(foreach ($name in @('.env', '.env.local', '.env.production', '.env.production.local')) {
        $path = Join-Path (Split-Path -Parent $FrontendDirectory) $name
        if (Test-Path -LiteralPath $path -PathType Leaf) {
            "$name=$((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash)"
        }
    })
    $inputHash = Get-BuildContentHash -Lines (@('frontend-build-cache-v1', $sourceHash) + $environment + $rootEnvironment)
    $outputHash = $null
    $indexPath = Join-Path $OutputDirectory 'index.html'
    if ((Test-Path -LiteralPath $indexPath -PathType Leaf) -and (Get-Item -LiteralPath $indexPath).Length -gt 0) {
        $outputHash = Get-BuildDirectoryHash -Directory $OutputDirectory
    }

    return [pscustomobject]@{ InputHash = $inputHash; OutputHash = $outputHash }
}

function Get-FrontendBuildCacheDecision {
    param(
        [Parameter(Mandatory = $true)][string]$FrontendDirectory,
        [Parameter(Mandatory = $true)][string]$OutputDirectory,
        [Parameter(Mandatory = $true)][string]$StatePath
    )

    $snapshot = Get-FrontendBuildSnapshot -FrontendDirectory $FrontendDirectory -OutputDirectory $OutputDirectory
    $reason = 'no valid successful frontend build state'
    try {
        $state = [System.IO.File]::ReadAllText($StatePath) | ConvertFrom-Json
        if ($state.Version -eq 1 -and $state.InputHash -eq $snapshot.InputHash -and
            $null -ne $snapshot.OutputHash -and $state.OutputHash -eq $snapshot.OutputHash) {
            return [pscustomobject]@{
                ShouldBuild = $false
                Reason = 'inputs and static assets match the last successful frontend build'
                DetectedPaths = @()
            }
        }
        $reason = 'frontend inputs or static assets changed since the last successful build'
    }
    catch {
        # Missing, corrupt, and obsolete state must cause a rebuild.
    }

    return [pscustomobject]@{
        ShouldBuild = $true
        Reason = $reason
        DetectedPaths = @('frontend/', 'backend/static/')
    }
}

function Save-FrontendBuildCache {
    param(
        [Parameter(Mandatory = $true)][string]$FrontendDirectory,
        [Parameter(Mandatory = $true)][string]$OutputDirectory,
        [Parameter(Mandatory = $true)][string]$StatePath,
        [Parameter(Mandatory = $true)][string]$ExpectedInputHash
    )

    $snapshot = Get-FrontendBuildSnapshot -FrontendDirectory $FrontendDirectory -OutputDirectory $OutputDirectory
    if ($snapshot.InputHash -ne $ExpectedInputHash) {
        throw 'Frontend inputs changed during compilation. Run the build again before deploying.'
    }
    if ($null -eq $snapshot.OutputHash) {
        throw "Frontend build did not produce a nonempty index.html in $OutputDirectory"
    }
    $state = [ordered]@{ Version = 1; InputHash = $snapshot.InputHash; OutputHash = $snapshot.OutputHash }
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $StatePath) | Out-Null
    [System.IO.File]::WriteAllText($StatePath, ($state | ConvertTo-Json), [System.Text.UTF8Encoding]::new($false))
}
