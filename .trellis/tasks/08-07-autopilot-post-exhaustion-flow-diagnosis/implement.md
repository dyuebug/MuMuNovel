# Implementation Plan: Autopilot Human Decision Audit

## Ordered Checklist

1. 增加 PostgreSQL Alembic revision，创建 `novel_autopilot_human_decisions` 与 Run 时间索引；
   同步 Rust migration catalog、head、升级/降级 DDL 和 metadata 测试。
2. 增加 SeaORM entity 并注册模型；为 repository 增加 owner-scoped 历史读取和安全错误映射。
3. 增加原子 human-decision repository command，把可选 guidance、Run CAS 和 audit insert 放入
   同一事务，并保持现有 transition 字段语义。
4. 改造 `submit_decision` 使用原子 command；保留 Accept 候选前置校验、任务调度和失败回退。
5. 扩展 Step history API，返回 `human_decisions` 安全白名单投影与 UTC `Z` 时间；历史为空。
6. 更新前端类型、API 获取、reducer/state 和 Workbench 时间线 union row，显示人工动作并稳定排序。
7. 增加 Rust repository/API 测试：Accept、Retry/Repair 后再次 Accept、Stop、stale version、非法
   状态、Accept 无候选、非 owner、事务回滚、调度失败保留审计、隐私白名单。
8. 更新 Playwright fixtures/assertions：耗尽 Step -> 人工 Accept -> Analyze；双 decision 事件；
   无审计旧 Run；窄视口表格与 Tooltip 不回归。
9. 运行格式化、编译、lint、类型检查和聚焦测试；检查 migration chain/head 与工作区差异。

## Expected Files

- `backend/alembic/postgres/versions/<new>_novel_autopilot_human_decisions.py`
- `backend/migrator_app/models/novel_autopilot_human_decision.py`
- `backend/migrator_app/models/__init__.py`
- `backend/tests/test_tools/test_migrator_model_registry.py`
- `backend-rs/src/services/schema_migration_metadata_service.rs`
- `backend-rs/src/models/novel_autopilot_human_decision.rs`
- `backend-rs/src/models/mod.rs`
- `backend-rs/src/services/novel_autopilot/repository.rs`
- `backend-rs/src/api/novel_autopilot_runs.rs`
- `frontend/src/features/novel-autopilot/types.ts`
- `frontend/src/features/novel-autopilot/reducer.ts`
- `frontend/src/features/novel-autopilot/useNovelAutopilotWorkbench.ts`
- `frontend/src/features/novel-autopilot/NovelAutopilotWorkbench.tsx`
- `frontend/e2e/novel-autopilot-workbench.spec.ts`

## Validation Commands

```powershell
cargo fmt --check --manifest-path "backend-rs/Cargo.toml"
cargo check --tests --manifest-path "backend-rs/Cargo.toml"
cargo test --manifest-path "backend-rs/Cargo.toml" novel_autopilot -- --nocapture
Set-Location "frontend"
npm run lint
npm run build
npx playwright test e2e/novel-autopilot-workbench.spec.ts
```

根据仓库实际 test filter 拆分 Rust 聚焦测试。若 Windows MSVC 再次出现 `LNK1318 PDB LIMIT`
等链接器环境错误，保留 `cargo check --tests` 结果，并明确哪些测试只编译、未执行。

## Risky Files and Rollback Points

- `repository.rs`：最大风险是改变 epoch/version/cursor 语义。实现前逐字段对照
  `transition_owned`，测试必须覆盖 queued 和 cancelled 两条目标状态。
- `schema_migration_metadata_service.rs`：Alembic head、Rust catalog、DDL steps 必须同步；遗漏会
  导致 readiness/migration executor 漂移。
- `NovelAutopilotWorkbench.tsx`：时间线 union row 不得改变原 Step 的章节、尝试、Tooltip、
  错误码和时间显示。
- 回滚时优先回滚应用代码；新增审计表可保留，禁止通过修改 Run/章节数据补偿。

## Pre-Start Gate

- [x] 根因和运行证据已写入 `research/diagnosis.md`。
- [x] PRD 有可测试验收标准和明确 out-of-scope。
- [x] 原子事务、API 白名单、兼容性和回滚已设计。
- [x] 用户审阅并批准本设计进入实现（2026-08-07）。
- [x] 运行 `task.py start` 后加载 `trellis-before-dev`，再开始业务代码修改。

## Completion Evidence

- `cargo fmt --check --manifest-path backend-rs/Cargo.toml` passed.
- `cargo check --tests --manifest-path backend-rs/Cargo.toml` passed with 38
  pre-existing warnings.
- Focused Rust tests executed with `rust-lld`, disabled test debuginfo, and
  disabled incremental compilation: migration metadata 40/40, human decision
  10/10, Stop 1/1, audit rollback 1/1, and Run API 11/11 passed.
- Frontend lint passed with 0 errors and 33 pre-existing Hook warnings; the
  production build passed.
- Workbench Playwright passed 14/14. Confirmed incident history covers
  exhausted Step -> Accept -> Analyze; multiple decisions use a separately
  identified synthetic fixture and do not infer the unknown 03:58:27 request.
- Migration Python syntax and `git diff --check` passed. No live Run, chapter,
  candidate, or production data was changed.
- Python Alembic model-registry test passed 1/1, proving the new table is present
  in `target_metadata` with matching foreign keys and stable read index.
- Timeline sorting parses RFC3339 values numerically; E2E covers reversed input
  with mixed whole-second and fractional-second timestamps.
