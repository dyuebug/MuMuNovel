# Rust Build Configurations and Compilation Boundaries

## 1. Scope / Trigger

Read this when changing Cargo dependencies/features, workspace crates, build
images, CI commands, or code behind optional database/MCP capabilities.
The production runtime is `backend-rs`; Python remains migration/test support.

## 2. Signatures

```text
default = postgres + sqlite + mcp-http + mcp-stdio
postgres -> sea-orm/sqlx-postgres
sqlite -> sea-orm/sqlx-sqlite
mcp-http -> shared mcp client + HTTP transport
mcp-stdio -> shared mcp client + child-process transport + tokio/process
```

The application depends on `mumu-generation-contract` for pure contract types,
canonical JSON/digests, legacy adapters, and snapshot projections. Service paths
re-export these types for compatibility. Pure contract tests belong to the library.

## 3. Contracts

- Default builds preserve both databases and both MCP transports.
- A production binary without either database feature fails to compile.
- `db::connection::connect` rejects an excluded configured driver before trying
  network/filesystem access, using `Database driver <driver> is not enabled in this build`.
- Excluded MCP connection methods retain their API signatures, return a clear
  capability error naming the missing feature, and do not register a session or
  start a child process. Excluded MCP tool operations explicitly fail.
- Password hashing owns its OS RNG capability (`argon2/std`); it must not rely
  on a PostgreSQL or MCP transitive feature to enable the random source.
- Preserve HTTP proxy, certificate, charset, HTTP/2, form/query, JSON, and stream
  support when adjusting reqwest. Keep public HTTP/SSE and stored JSON contracts.
- The contract library must not depend on ORM, HTTP, Provider, or task runtime.
  Moving a file into a sibling `mod` does not establish a Cargo compilation unit.
- Decode SSE bytes after a full line has arrived. A TCP/HTTP chunk may end inside
  a multibyte UTF-8 character; lossy decoding each chunk corrupts valid text.

## 4. Validation and Error Matrix

| Configuration / action | Required result |
| --- | --- |
| Default | Both database drivers and both MCP transport paths compile and run |
| `--no-default-features --features postgres` | SQLite/MCP fail explicitly; PostgreSQL remains usable |
| `--no-default-features --features sqlite` | SQLite query and password hashing work; PostgreSQL/MCP fail explicitly |
| `--features postgres,mcp-http` without defaults | HTTP MCP handshake, tools, cache, errors, and disconnect work; stdio is rejected |
| `--features postgres,mcp-stdio` without defaults | stdio handshake/tools/env/UTF-8/disconnect work; HTTP is rejected |
| Workspace test execution | Library contract tests run once, in the library target |
| Valid UTF-8 split across SSE chunks | Chinese content/reasoning/tool arguments remain exact |
| Contract input changed | Consumer invalidation remains expected; do not promise universal rebuild savings |

## 5. Good / Base / Bad Cases

- Good: verify each reduced configuration in a separate CI job; the default job
  runs `--workspace` tests so the extracted contract suite is not omitted.
- Base: moving inline tests improves navigation but does not reduce production
  compilation by their line count; those items were already excluded by cfg.
- Bad: rely on the feature union to prove a SQLite-only build, silently remove
  stdio from default deployment, or delete a lockfile package solely because it
  looks unused without checking the active target graph.

## 6. Required Verification

```powershell
cargo fmt --all --manifest-path "backend-rs/Cargo.toml" -- --check
cargo check --locked --workspace --manifest-path "backend-rs/Cargo.toml"
cargo test --locked --workspace --manifest-path "backend-rs/Cargo.toml"
cargo clippy --locked --workspace --all-targets --manifest-path "backend-rs/Cargo.toml" -- -D clippy::correctness -D clippy::suspicious
```

For every reduced configuration, separately run `cargo check` and
`cargo test ... feature_` and `cargo test ... password_hash_service::tests` with
`--no-default-features --features <selection>`.
MCP stdio and local TLS tests require Python (`MUMU_TEST_PYTHON` can override it).
Fixtures use only loopback/Python standard library and public test certificates;
never install a fixture CA into the OS trust store.

Local proxy/CA builder tests prove reqwest transport behavior; they do not imply
that production Providers acquired a new user-configurable CA/proxy interface.
Use a fresh isolated PostgreSQL database for the ignored CAS concurrency test.

Build measurements must record target, profile, jobs, linker, debug policy,
features, toolchain, lockfile/source identity, RAM, and repeated medians/variance.
Keep cold, unchanged, leaf-edit, shared-contract-edit, and test compilation
separate. Never clear the developer's cache to measure a cold scenario.

## 7. Wrong vs Correct

```rust
// Wrong: a valid character can span two network chunks.
buffer.push_str(&String::from_utf8_lossy(&chunk));
```

```rust
// Correct: keep bytes until an entire SSE line can be decoded.
buffer.extend_from_slice(&chunk);
while let Some(end) = buffer.iter().position(|byte| *byte == b'\n') {
    let bytes = buffer.drain(..=end).collect::<Vec<_>>();
    let line = String::from_utf8_lossy(&bytes);
    // Continue with the existing SSE event parser.
}
```

```powershell
# Wrong after library extraction: root package alone omits dependency tests.
cargo test --manifest-path "backend-rs/Cargo.toml"
# Correct: validate both application and contract test targets.
cargo test --workspace --manifest-path "backend-rs/Cargo.toml"
```
