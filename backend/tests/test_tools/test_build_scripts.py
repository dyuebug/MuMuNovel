"""Run build-script regressions without Docker, npm, Git, or a database."""

import base64
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


REPO_ROOT = Path(__file__).resolve().parents[3]
HOSTS = [path for name in ("powershell.exe", "pwsh") if (path := shutil.which(name))]


@unittest.skipUnless(HOSTS, "PowerShell is required for build-script regressions")
class BuildScriptsTest(unittest.TestCase):
    def setUp(self):
        self.temporary_directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary_directory.cleanup)
        self.root = Path(self.temporary_directory.name)

    def prepare_fixture(self, root):
        self.frontend = root / "frontend"
        self.output = root / "static"
        self.state = root / "cache" / "frontend.json"
        for directory in (self.frontend / "src", self.output / "assets"):
            directory.mkdir(parents=True)
        (self.frontend / "src" / "main.ts").write_text("export const value = 1", encoding="utf-8")
        (self.frontend / "package-lock.json").write_text('{"version": 1}', encoding="utf-8")
        (self.frontend / ".env.production").write_text("VITE_TEST=original", encoding="utf-8")
        (self.output / "index.html").write_text('<script src="/assets/main.js"></script>', encoding="utf-8")
        (self.output / "assets" / "main.js").write_text("compiled", encoding="utf-8")

    def run_powershell(self, script):
        environment = {
            name: value for name, value in os.environ.items()
            if not name.upper().startswith("VITE_")
            and name.upper() not in ("NODE_ENV", "BUNDLE_REPORT", "PSMODULEPATH")
        }
        bootstrap = """
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
. (Join-Path $env:BUILD_TEST_REPO 'deploy/frontend-build-cache.ps1')
$FrontendDirectory = $env:BUILD_TEST_FRONTEND
$FrontendOutputDirectory = $env:BUILD_TEST_OUTPUT
$FrontendBuildStatePath = $env:BUILD_TEST_STATE
$cacheArgs = @{ FrontendDirectory = $FrontendDirectory; OutputDirectory = $FrontendOutputDirectory; StatePath = $FrontendBuildStatePath }
function Save-TestBuild {
    $snapshot = Get-FrontendBuildSnapshot -FrontendDirectory $FrontendDirectory -OutputDirectory $FrontendOutputDirectory
    Save-FrontendBuildCache @cacheArgs -ExpectedInputHash $snapshot.InputHash
}
function Import-TestFunctions {
    param([string]$File)
    $tokens = $null
    $parseErrors = $null
    $ast = [System.Management.Automation.Language.Parser]::ParseFile((Join-Path $env:BUILD_TEST_REPO $File), [ref]$tokens, [ref]$parseErrors)
    if ($parseErrors.Count -gt 0) { throw ($parseErrors | Out-String) }
    $definitions = $ast.EndBlock.Statements | Where-Object { $_ -is [System.Management.Automation.Language.FunctionDefinitionAst] }
    return [scriptblock]::Create(($definitions.Extent.Text -join "`n"))
}
"""
        encoded = base64.b64encode((bootstrap + script).encode("utf-16-le")).decode("ascii")
        results = []
        for index, host in enumerate(HOSTS):
            with self.subTest(host=host):
                self.prepare_fixture(self.root / f"{index} build 测试")
                environment.update(
                    BUILD_TEST_REPO=str(REPO_ROOT), BUILD_TEST_FRONTEND=str(self.frontend),
                    BUILD_TEST_OUTPUT=str(self.output), BUILD_TEST_STATE=str(self.state),
                )
                result = subprocess.run(
                    [host, "-NoProfile", "-NonInteractive", "-EncodedCommand", encoded],
                    env=environment, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=60,
                )
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                results.append(json.loads(result.stdout.strip()))
        return results

    def test_missing_or_corrupt_state_requires_build(self):
        for result in self.run_powershell("""
$missing = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
New-Item -ItemType Directory -Force -Path (Split-Path $FrontendBuildStatePath) | Out-Null
[IO.File]::WriteAllText($FrontendBuildStatePath, '{broken')
$broken = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
[IO.File]::WriteAllText($FrontendBuildStatePath, '{"Version": 99}')
$outdated = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
@($missing, $broken, $outdated) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [True, True, True])

    def test_successful_build_reuses_identical_content_and_ignores_generated_files(self):
        for result in self.run_powershell("""
Save-TestBuild
$initial = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
foreach ($directory in @('node_modules', 'dist', 'test-results', '.vite')) {
    $path = Join-Path $FrontendDirectory $directory
    New-Item -ItemType Directory -Force -Path $path | Out-Null
    [IO.File]::WriteAllText((Join-Path $path 'generated.txt'), [Guid]::NewGuid().ToString())
}
[IO.File]::WriteAllText((Join-Path $FrontendDirectory 'tsconfig.app.tsbuildinfo'), 'cache')
$afterGenerated = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
(Get-Item -LiteralPath (Join-Path $FrontendDirectory 'src/main.ts')).LastWriteTime = Get-Date
$afterTouch = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
@($initial, $afterGenerated, $afterTouch) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [False, False, False])
        self.assertFalse(self.state.read_bytes().startswith(b"\xef\xbb\xbf"))

    def test_source_lockfile_environment_file_and_file_inventory_changes_invalidate_cache(self):
        for result in self.run_powershell("""
$results = @()
foreach ($relative in @('src/main.ts', 'package-lock.json', '.env.production', 'public/added.txt', 'scripts/build.mjs')) {
    Save-TestBuild
    $path = Join-Path $FrontendDirectory $relative
    New-Item -ItemType Directory -Force -Path (Split-Path $path) | Out-Null
    [IO.File]::WriteAllText($path, [Guid]::NewGuid().ToString())
    $results += (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
}
Save-TestBuild
Remove-Item -LiteralPath (Join-Path $FrontendDirectory 'src/main.ts')
$results += (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
$results | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [True] * 6)

    def test_missing_empty_or_modified_static_assets_require_build(self):
        for result in self.run_powershell("""
Save-TestBuild
Remove-Item -LiteralPath (Join-Path $FrontendOutputDirectory 'assets/main.js')
$missingAsset = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
[IO.File]::WriteAllText((Join-Path $FrontendOutputDirectory 'assets/main.js'), 'rebuilt')
Save-TestBuild
[IO.File]::WriteAllText((Join-Path $FrontendOutputDirectory 'assets/main.js'), 'tampered')
$changedAsset = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
Save-TestBuild
[IO.File]::WriteAllText((Join-Path $FrontendOutputDirectory 'index.html'), '')
$emptyIndex = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
Remove-Item -LiteralPath (Join-Path $FrontendOutputDirectory 'index.html')
$missingIndex = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
@($missingAsset, $changedAsset, $emptyIndex, $missingIndex) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [True] * 4)

    def test_environment_changes_invalidate_cache_without_storing_values(self):
        for result in self.run_powershell("""
Save-TestBuild
$env:VITE_BUILD_TEST = 'private-build-value'
$changed = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
Save-TestBuild
$reused = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
$containsValue = [IO.File]::ReadAllText($FrontendBuildStatePath).Contains('private-build-value')
$env:BUNDLE_REPORT = '1'
$reportChanged = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
@($changed, $reused, $containsValue, $reportChanged) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [True, False, False, True])

    def test_repository_root_environment_changes_invalidate_cache(self):
        for result in self.run_powershell("""
Save-TestBuild
$path = Join-Path (Split-Path -Parent $FrontendDirectory) '.env'
[IO.File]::WriteAllText($path, 'APP_PORT=8001')
$added = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
Save-TestBuild
[IO.File]::WriteAllText($path, 'APP_PORT=8002')
$changed = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
Save-TestBuild
Remove-Item -LiteralPath $path
$removed = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
@($added, $changed, $removed) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [True, True, True])

    def test_inputs_changed_during_build_cannot_be_marked_successful(self):
        for result in self.run_powershell("""
$snapshot = Get-FrontendBuildSnapshot -FrontendDirectory $FrontendDirectory -OutputDirectory $FrontendOutputDirectory
[IO.File]::WriteAllText((Join-Path $FrontendDirectory 'src/main.ts'), [Guid]::NewGuid().ToString())
$rejected = $false
try { Save-FrontendBuildCache @cacheArgs -ExpectedInputHash $snapshot.InputHash } catch { $rejected = $true }
@($rejected, (Test-Path -LiteralPath $FrontendBuildStatePath)) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [True, False])

    def test_missing_output_cannot_be_marked_successful(self):
        for result in self.run_powershell("""
Remove-Item -LiteralPath (Join-Path $FrontendOutputDirectory 'index.html')
$rejected = $false
try { Save-TestBuild } catch { $rejected = $_.Exception.Message.Contains('index.html') }
@($rejected, (Test-Path -LiteralPath $FrontendBuildStatePath)) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [True, False])

    def test_nested_source_directory_named_build_is_not_excluded(self):
        for result in self.run_powershell("""
Save-TestBuild
$nested = Join-Path $FrontendDirectory 'src/build'
New-Item -ItemType Directory -Force -Path $nested | Out-Null
[IO.File]::WriteAllText((Join-Path $nested 'source.ts'), 'export const nested = true')
(Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild | ConvertTo-Json -Compress
"""):
            self.assertTrue(result)

    def test_explicit_flags_override_cache_and_conflicting_flags_fail(self):
        for result in self.run_powershell("""
. (Import-TestFunctions 'redeploy-fast.ps1')
$BuildFrontend = $false
$SkipFrontendBuild = $true
$skip = (Resolve-FrontendBuildDecision).ShouldBuild
Save-TestBuild
$BuildFrontend = $true
$SkipFrontendBuild = $false
$force = (Resolve-FrontendBuildDecision).ShouldBuild
$SkipFrontendBuild = $true
$conflict = $false
try { Resolve-FrontendBuildDecision | Out-Null } catch { $conflict = $true }
@($skip, $force, $conflict) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [False, True, True])

    def test_failed_build_invalidates_state_and_restores_working_directory(self):
        for result in self.run_powershell("""
. (Import-TestFunctions 'redeploy-fast.ps1')
function Invoke-LoggedCommand { throw 'simulated compiler failure' }
function Get-Command { return $true }
Save-TestBuild
$original = (Get-Location).Path
$failed = $false
try { Build-FrontendAssets } catch { $failed = $_.Exception.Message.Contains('simulated compiler failure') }
@($failed, (Test-Path -LiteralPath $FrontendBuildStatePath), ((Get-Location).Path -eq $original)) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [True, False, True])

    def test_successful_build_saves_cache_and_rejects_redirected_output(self):
        for result in self.run_powershell("""
. (Import-TestFunctions 'redeploy-fast.ps1')
function Invoke-LoggedCommand { }
function Get-Command { return $true }
Build-FrontendAssets
$cached = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
$env:VITE_OUT_DIR = $FrontendOutputDirectory
Build-FrontendAssets
$absoluteOutputCached = (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild
$env:VITE_OUT_DIR = '../different-output'
$rejected = $false
try { Build-FrontendAssets } catch { $rejected = $_.Exception.Message.Contains('VITE_OUT_DIR') }
@($cached, $absoluteOutputCached, $rejected) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [False, False, True])

    def test_pnpm_fallback_saves_successful_cache(self):
        for result in self.run_powershell("""
. (Import-TestFunctions 'redeploy-fast.ps1')
function Invoke-LoggedCommand { param($Command, $Label); $script:captured = $Command }
function Get-Command { param($Name); if ($Name -eq 'pnpm') { return $true } }
Build-FrontendAssets
@(($script:captured[0] -eq 'pnpm'), ($script:captured[1] -eq 'build'), (Get-FrontendBuildCacheDecision @cacheArgs).ShouldBuild) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [True, True, False])

    def test_service_build_preserves_cache_mirror_and_proxy_arguments(self):
        for result in self.run_powershell("""
. (Import-TestFunctions 'deploy-strangler.ps1')
function Invoke-LoggedCommand { param($Command, $Label); $script:captured = $Command }
$ComposeFile = 'docker-compose.strangler.yml'
$NoCache = $true
$UseCnMirror = $true
$SkipFrontendBuild = $false
$env:HTTP_PROXY = 'http://127.0.0.1:12345'
Build-ServiceImage -ServiceName 'rust-backend'
@(
    ($script:captured -contains '--no-cache'),
    ($script:captured -contains 'USE_CN_MIRROR=true'),
    ($script:captured -contains 'HTTP_PROXY=http://127.0.0.1:12345'),
    ($script:captured -contains 'http_proxy=http://127.0.0.1:12345'),
    ($script:captured[-1] -eq 'rust-backend')
) | ConvertTo-Json -Compress
"""):
            self.assertEqual(result, [True] * 5)

    def test_full_deploy_builds_shared_image_once(self):
        script = (REPO_ROOT / "deploy-strangler.ps1").read_text(encoding="utf-8")
        self.assertEqual(script.count("Build-ServiceImage -ServiceName"), 1)
        self.assertIn("Build-ServiceImage -ServiceName $RustService", script)
        compose = (REPO_ROOT / "docker-compose.strangler.yml").read_text(encoding="utf-8")
        for name in ("db-migrator", "rust-backend"):
            service = compose.split(f"  {name}:\n", 1)[1].split("\n  #", 1)[0]
            self.assertIn("context: ./backend-rs", service)
            self.assertIn("dockerfile: Dockerfile", service)
            self.assertIn("image: mumunovel-rust:latest", service)


if __name__ == "__main__":
    unittest.main()
