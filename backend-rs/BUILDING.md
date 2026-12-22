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
