# Technical Design: Rust Build and Readability Roadmap

## Status

Research and the agreed first implementation slice are complete in the working
tree. See `research/architecture-review.md` section 9 and `acceptance-audit.md`
for final inventories, repeated scenario measurements, independent feature tests,
runtime acceptance, Linux Rust 1.88 builds, and the Docker daemon limitation.
The baseline counts remain in `research/source_inventory.json`; current counts
including new source files are in `research/source_inventory_after.json`.

## Baseline architecture and constraints

The application currently ships one Axum binary containing runtime APIs,
generation/workflow services, AI and MCP clients, SeaORM access, migration CLI,
and diagnostic/smoke projections. React uses modular clients, feature directories,
Zustand stores, and lazy routes. Python is migration/reference/test support.

Preserve current HTTP/SSE payloads, database columns, stored checkpoints, resume
semantics, cancellation, and Run/Step version/epoch checks. The user confirmed
preserving PostgreSQL, SQLite, MCP stdio, and MCP HTTP. Reduced builds must be
explicit selections; the default must retain the currently supported capability set.

## Design A: Dependencies and build policy first

1. Audit exact used dependency capabilities. Candidate feature reductions include
   rmcp server/macros defaults, unused SeaORM extension types, and Tokio full.
2. Treat duplicate reqwest versions and native-tls/rustls as a compatibility
   decision. Unification may require an explicit version/toolchain change; it is
   not a safe automatic patch. Preserve provider proxy and certificate behavior.
3. Keep shared dev/release settings in the crate/workspace profile configuration.
   Keep platform-specific linker choices platform-specific. Docker currently uses
   mold; it is not a missing optimization.
4. Retain CI rust-cache and compare alternate cache strategies only when evidence
   shows a bottleneck. Avoid cargo clean during routine builds.
5. Expose Docker dependency-cache warmup failure; evaluate BuildKit cache mounts
   or cargo-chef only if their complexity is justified. Keep flags consistent.

Trade-off: reducing default features can reveal hidden transitive feature
dependencies. Validate supported configurations separately; the union build alone
can conceal a missing feature.

## Design B: Improve module ownership without changing behavior

- Move large inline test modules to adjacent `tests.rs` or named test modules,
  retaining their visibility and test names where practical. This improves
  reading; it does not introduce a separate Cargo compilation boundary.
- Separate static diagnostic/source-map metadata from decisions that affect real
  execution. Retain live smoke checks and stable response projections.
- Prefer versioned manifest data plus small projection functions for static
  metadata. Embedded manifests still invalidate their crate on edits; runtime
  manifests require deployment and version consistency checks.
- Type stable internal generation/quality/checkpoint decisions incrementally,
  leaving dynamic provider and wire JSON at boundaries. Preserve absent/null
  semantics and extension fields.
- Apply comments to invariants and intentional ordering. Use existing style and
  avoid repeating the function name or reproducing migration history.

## Design C: Establish compilable dependency boundaries

Break confirmed two-way imports before crate extraction. Neutral shared helpers
and contracts belong below both callers. Runtime dependency composition belongs
above business policy. Do not introduce traits for every existing function.

Potential dependency direction after a measured pilot:

```text
server composition -> workflows/application -> contracts/pure policy
server composition -> infrastructure         -> contracts/pure policy
```

Introduce a concrete port only where workflow depends on infrastructure behavior
and the boundary genuinely requires substitution; wire implementations at the
server. SeaORM entities may initially stay with persistence infrastructure rather
than forcing database derives into pure contracts. Do not create a separate crate
for every `*_owner.rs` file or every service.

Extract the smallest stable pure policy/contracts package first. Measure ordinary
leaf edits and shared-contract edits before further subdivision. Cold builds may
stay unchanged or regress even if some warm builds improve.

Runtime and migration may eventually use different binaries only if they have
separate dependency graphs. Adding two binary entrypoints over a library that
unconditionally includes all modules does not remove that library's build work.
Preserve the existing migration CLI until deployment contracts are migrated.

## Verification and measurement design

- Baseline Linux deployment builds and Windows local builds separately.
- Capture toolchain, target, profile, features, lockfile identity, CPU/RAM, jobs,
  wall time, and peak memory; repeat comparable scenarios and compare medians.
- Separate cold dependency build, warm/no-change build, leaf source edit, shared
  contract edit, production check, and test compilation without execution.
- Test filters do not isolate compilation of the current single test target.
- Define measurable performance targets only after the baseline. No arbitrary
  percentage reduction is an acceptance fact at planning time.

## Compatibility and rollback

One reversible change per implementation slice. Preserve old API facades and
manifest projections during transition. Dependency changes carry their lockfile
change together. Revert the responsible slice if supported feature behavior,
recovery fences, or compiler/resource metrics regress. Do not delete Python
reference support or historical source maps without consumer analysis.

## Confirmed build configuration policy

The user selected retaining all PostgreSQL, SQLite, and MCP capabilities while
reducing dependencies through explicit build configurations. Removing existing
capabilities or silently narrowing the default build is outside scope.

Keep the configuration matrix small: a full-capability default plus reduced
configurations with demonstrated use. The first slice defines
`postgres`, `sqlite`, `mcp-http`, and `mcp-stdio` features with a full default.
A capability excluded at compile
time must be handled explicitly at its boundary rather than causing an obscure
runtime failure. Every supported configuration needs independent verification;
building their feature union alone can hide missing declarations. The verified
compiler matrix and completed runtime checks are recorded in the review.
