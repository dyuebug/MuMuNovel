# Backend build configurations

For ownership and regression scope see the [Rust guide](CLAUDE.md) and [architecture roadmap](../docs/architecture/evolution.zh-CN.md). Keep the generation contract free of HTTP, ORM and task dependencies. Measure build time separately from behavior and maintainability.


Run these commands from the repository root with the checked-in Cargo.lock.
The default build keeps PostgreSQL, SQLite, MCP HTTP, and MCP stdio enabled.

```powershell
cargo build --locked --manifest-path "backend-rs/Cargo.toml"
```

## Explicit reduced builds

| Capability set | Cargo arguments after the manifest |
| --- | --- |
| PostgreSQL, no MCP | `--no-default-features --features postgres` |
| SQLite, no MCP | `--no-default-features --features sqlite` |
| PostgreSQL + MCP HTTP | `--no-default-features --features postgres,mcp-http` |
| PostgreSQL + MCP stdio | `--no-default-features --features postgres,mcp-stdio` |

For example:

```powershell
cargo build --locked --manifest-path "backend-rs/Cargo.toml" --no-default-features --features sqlite
```

At least one database feature is required. A database URL selecting a driver
excluded from the executable produces an explicit startup error. Existing MCP
configuration/API entrypoints remain available, but a connection or tool request
requiring an excluded capability returns an explicit error. Set deployment
configuration to match the executable's selected capabilities.

Features are additive. To verify a reduced configuration, build it separately;
an all-features build can hide accidental dependencies between features. The
standalone `mcp` feature supplies shared client support; use `mcp-http` and/or
`mcp-stdio` to select usable transports.

## Compilation boundaries

`crates/generation-contract` owns pure generation contract types, canonical JSON,
digests, adapters, and snapshot projections. It has no database, HTTP, provider,
or task-runtime dependencies. Existing service paths re-export its public types
and functions for application compatibility.

Keep the dependency direction from server/services to this crate. A new service
module inside the binary does not itself create an independent Cargo build unit.

Existing pure contract tests live in the library rather than being compiled a
second time in the application. When running tests, use `cargo test --workspace`
for both packages or `cargo test -p mumu-generation-contract` for contract tests;
append the manifest argument above when running from the repository root.

## Platform policy and measurements

The root `.cargo/config.toml` selects toolchain LLD for Windows MSVC to avoid the
observed large-binary PDB limit. It is discovered when Cargo runs from the root or
its subdirectories. Docker selects mold and keeps its existing low-memory release
policy. Windows compiler success does not establish Docker compatibility.

`tools/build_metrics.py` records toolchain, lockfile hash, wall time, and sampled
process-tree RSS for a selected target directory. It never clears build caches.
Use a new directory for a target-cold run, then reuse it for unchanged/edit runs.
Compare the same target, profile, jobs, feature set, linker, and debug policy;
repeat runs and report medians before claiming a stable improvement.

The architecture task report records repeated build scenarios, full workspace and
independent DB/MCP configuration tests, provider transport regressions, and a real
Linux Rust 1.88 build. Docker image compilation still requires a working daemon.
Compile checks do not replace runtime checks. CI also runs password_hash_service::tests
for each reduced configuration so OS RNG ownership cannot depend on another driver.

## Windows deployment builds

The root `deploy-strangler.ps1` builds `rust-backend` once. The `db-migrator`
service uses the same Dockerfile, context, and `mumunovel-rust:latest` tag, so it
reuses that image. Migration execution and runtime health checks remain separate.
`-NoCache` and `-UseCnMirror` continue to be forwarded as Docker build options.

`redeploy-fast.bat` checks frontend source and static output contents against
`logs/ops/frontend-build-state.json`. This ignored local file contains hashes
from a successful frontend build. Inputs include frontend files, lockfiles,
configuration, frontend and repository-root production environment files,
`VITE_*`, `NODE_ENV`, and `BUNDLE_REPORT`.
Generated dependency, build, test-output and TypeScript cache files are excluded.
Git availability and committed/uncommitted status do not affect the decision.
The cache does not inspect installed `node_modules` contents or Node/package-manager
versions. Force a build with `-BuildFrontend` after manually changing installed
dependencies or upgrading the build toolchain.

The first run, a missing or corrupt state file, changed inputs, and changed or
missing static files require a frontend build. An interactive console asks for
confirmation. Unchanged inputs and complete matching output skip the build.
Build failures invalidate the previous state. Input changes during compilation
and a missing or empty output `index.html` prevent recording success.

Use `redeploy-fast.bat -BuildFrontend` to force a frontend build, or
`redeploy-fast.bat -SkipFrontendBuild` to explicitly reuse existing assets.
Deployment serves `backend/static`, so clear an isolated `VITE_OUT_DIR` override
before building deployment assets. These commands perform deployment and database
migration as well as compilation. The regression suite performs neither.

Run build-script tests from the repository root without extra Python packages.
When available, both Windows PowerShell 5.1 and PowerShell 7 are exercised.

```powershell
python -m unittest discover -s backend/tests/test_tools -p test_build_scripts.py -v
```
