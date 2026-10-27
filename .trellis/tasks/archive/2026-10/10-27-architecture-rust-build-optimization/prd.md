# 项目架构与 Rust 编译成本优化分析

## Goal

Provide an evidence-based review of the current project architecture and source
size, then propose a staged roadmap to reduce Rust compilation work and improve
readability, including a concrete policy and locations for necessary comments.

## Requirements

- Count tracked source files with explicit exclusions and separate application,
  tests, migration support, and embedded data where practical.
- Describe the current runtime and dependency boundaries from code and deployment
  configuration rather than historical architecture documents.
- Identify compilation and readability hotspots with file/line evidence.
- Prioritize small, compatible changes before structural changes; distinguish
  static evidence, estimates, and measurements still needed.
- Persist the report, technical design, and ordered implementation roadmap.
- Preserve all existing PostgreSQL, SQLite, and MCP capabilities. Allow explicit
  build configurations to select subsets while retaining current default behavior.

## Acceptance Criteria

- [x] Reproducible source counts and counting limitations are documented.
- [x] Runtime architecture and dependency direction are mapped.
- [x] Build recommendations distinguish cold builds, incremental builds, tests,
      linking, and source readability.
- [x] Roadmap names affected modules, risks, validation criteria, and rollback.
- [x] Comment guidance explains invariants and decisions with concrete examples.
- [x] No unmeasured speedup is presented as measured.
- [x] Future implementation retains the full-capability default and validates each
      supported reduced configuration independently, including MCP HTTP and stdio.

## Notes

- User approved task creation and planning in this conversation.
- User confirmed retaining all PostgreSQL, SQLite, and MCP capabilities with
  configuration-based build reduction; removing a capability is outside scope.
- Analysis/planning and the agreed first implementation slice are complete in
  the working tree. Repeated build measurements, full workspace tests, independent
  feature/runtime checks, frontend regressions, and Linux Rust 1.88 build evidence
  are recorded in the review and acceptance-audit.md. Docker image validation
  remains an explicitly documented environment limitation.
- Preserve API/SSE contracts, stored task/checkpoint shapes, and database behavior.
- Do not delete historical compatibility evidence on naming alone.
- Existing untracked user directories and scratch files are outside this review.
- The session does not expose update_plan; progress is recorded in implement.md
  and concise user-facing updates.
