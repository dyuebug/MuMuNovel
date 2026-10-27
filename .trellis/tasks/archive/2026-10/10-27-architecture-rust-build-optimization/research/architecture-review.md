# Architecture, Source Size, and Rust Build Review

## 1. Scope and evidence

Sections 2–8 describe the pre-change source snapshot and the longer-term roadmap.
The agreed first implementation slice and its runtime acceptance are complete in
the working tree; section 9 records final inventories, repeated measurements,
tests, and the remaining Docker environment limitation. Deferred architecture
ideas remain recommendations rather than completed implementation.

Reproduce the source inventory from the repository root:

```powershell
python ".trellis/tasks/archive/2026-10/10-27-architecture-rust-build-optimization/research/source_inventory.py" --include-untracked
```

`source_inventory.json` preserves the original tracked-source snapshot. The
script now defaults to a separate `source_inventory_current.json`; use
`--include-untracked` while extracted files are not yet committed. The post-change
snapshot is `source_inventory_after.json`. Comparing tracked files alone after
moving implementations to new files would incorrectly report code deletion.

The inventory includes `.rs`, `.py`, `.ts`, `.tsx`, `.js`, `.jsx`, `.css`, and
`.mjs` files under `backend-rs/`, `backend/`, and `frontend/`. Counts exclude
untracked files, dependencies, build output, JSON/SQL assets, documentation, and
other languages. Physical lines include blanks; nonempty lines exclude whitespace
only lines but include comments and string literals. Neither measure is semantic
SLOC. The files are selected from the Git index but their working contents are read.

Rust test/runtime separation uses a small lexical scanner for exact `cfg(test)`
items and their external module files, including comma-terminated cfg-gated fields. It handles Rust string/comment braces but
is not an AST, macro expander, feature resolver, or reachability analysis. Treat
these figures as estimates. Test-only means excluded from an ordinary non-test
build, not unimportant or removable. A runtime-looking function may still be
unreachable or eliminated by optimization.

## 2. Baseline architecture

```mermaid
flowchart TD
  UI[React / TypeScript / Ant Design] --> Client[Feature modules, Zustand, HTTP and SSE clients]
  Client --> Gateway[Nginx]
  Gateway --> Server[Axum router and authentication]
  Server --> Services[Generation, project and workflow services]
  Services --> AI[AI providers and MCP client]
  Services --> DB[SeaORM: PostgreSQL / SQLite]
  Services --> Tasks[Task registry, streams and file persistence]
  Services --> Durable[Autopilot Run / Step repositories]
  Durable --> DB
  CLI[Same Rust executable: migration / readiness CLI] --> DB
```

- **Runtime owner:** Rust owns API, health endpoints, background execution, and
  SPA/static fallback. `backend-rs/src/main.rs:3` includes the complete application
  in a single binary crate. `api/router.rs` composes routes and injected state.
- **Frontend:** React 18, Vite 7, Ant Design, React Router, Zustand, Axios.
  `app/router/AppRouter.tsx:18` already lazy-loads pages. `services/api.ts:1` is a
  documented compatibility facade over modular service clients, not an unrefactored
  monolithic API client.
- **Application layer:** `services/mod.rs` declares 91 top-level service modules
  including test-only fixtures. Chapter generation is already distributed across
  preparation, runtime, candidate execution, quality, snapshots, and recovery.
- **Persistence:** SeaORM entities are under `models/`. Generic background task
  records also have a registry, file persistence, recovery, and SSE projection.
  Durable whole-book execution separately uses database Run/Step records and
  version/epoch fences. These persistence mechanisms serve different purposes.
- **Migration/deployment:** Compose currently uses the Rust executable for both
  runtime and the migration job. Python remains as Alembic history, migration
  support, tooling, and regression/reference code. There is no tracked
  `backend/app/` business runtime. Historical migration names and source maps
  should not be treated as evidence that Python still serves production APIs.

## 3. Baseline source inventory

| Scope | Files | Physical lines | Nonempty lines |
| --- | ---: | ---: | ---: |
| Rust source | 344 | 234,985 | 218,727 |
| Frontend `src/` | 394 | 102,510 | 91,078 |
| Frontend E2E | 88 | 16,437 | 14,721 |
| Frontend scripts/config | 7 | 729 | 644 |
| Python tests and reference support | 209 | 101,587 | 88,265 |
| Python migrations, migration models, tools, scripts | 67 | 10,754 | 8,912 |
| **Total selected source** | **1,109** | **467,002** | **422,347** |

### Rust distribution

| Layer | Files | Physical | Nonempty | Estimated non-test nonempty |
| --- | ---: | ---: | ---: | ---: |
| services | 241 | 163,307 | 152,396 | 91,325 |
| api | 42 | 61,157 | 56,760 | 31,895 |
| ai | 9 | 4,605 | 4,235 | 3,126 |
| models | 34 | 1,140 | 1,041 | 1,041 |
| tasks | 7 | 2,190 | 1,973 | 1,043 |
| db, middleware, mcp, utils, root | 11 | 2,586 | 2,322 | 1,502 |
| **Total** | **344** | **234,985** | **218,727** | **129,932** |

Estimated test-gated content is **88,795 nonempty lines (40.6%)**. This is why
counting all Rust lines as production compilation work would be misleading.

### Interpreting large files

| File | Physical | Estimated non-test nonempty | Interpretation |
| --- | ---: | ---: | --- |
| `services/chapter_batch_generation_runtime_state_service.rs` | 6,085 | 240 | Primarily facade/metadata plus inline tests; child modules own behavior |
| `api/health.rs` | 5,080 | 1,529 | Health and migration smoke logic mixed with nested tests |
| `services/schema_migration_metadata_service.rs` | 4,757 | 3,380 | Real migration/execution responsibilities plus catalog and tests |
| `services/chapter_generation_runtime_service/story_repair_quality_context_owner.rs` | 3,328 | 2,630 | Large runtime quality/context responsibility |
| `services/novel_autopilot/repository.rs` | 2,902 | 2,595 | Large transactional repository with important safety invariants |

Frontend reading hotspots include `Outline.tsx` (6,676 physical / 2,794 nonempty),
`Inspiration.tsx` (2,679 / 2,476), `Chapters.tsx` (2,380 / 2,076), and
`AIProjectGenerator.tsx` (2,165 / 1,989). The large blank-line contribution in
Outline should not be confused with equivalent business complexity.

## 4. Rust compilation findings

### 4.1 One application crate is the principal structural boundary

Baseline Cargo metadata reported one binary target, no library target, no workspace
members beyond this package, and no package-defined feature flags. All runtime
modules are included by `main.rs`.

Changing a Rust source file dirties this application compilation unit, although
rustc incremental queries/codegen can reuse prior work. Splitting a file into
more `mod` files does not create independent Cargo build artifacts. Extracting a
stable crate can improve reuse; dependencies and consumers still rebuild when
their relevant inputs change. Shared-type changes may invalidate many consumers.
Workspace extraction can also add overhead and does not guarantee a faster cold
build. Small crate count and measured boundaries are preferable.

### 4.2 Dependency features offer an earlier opportunity

The offline Linux normal/build dependency tree resolves **267 package/version
pairs including the application**. This is a dependency-graph count, not a
measurement of rustc invocations, CPU cost, or compile duration.

- `Cargo.toml:22` directly uses reqwest **0.12.28**; rmcp **1.6.0** pulls reqwest
  **0.13.3**. Both appear in the active Linux tree. Consolidation requires a
  deliberate compatibility/toolchain review, not a forced lockfile patch.
- Direct reqwest retains default TLS features. Linux inversion confirms the
  `reqwest -> native-tls -> openssl-sys` chain; SeaORM separately selects rustls.
  Evaluate a single supported TLS policy while preserving proxy, certificate,
  custom CA, and streaming behavior.
- SeaORM defaults enable decimal, time, JSON, chrono, UUID, and macros. Audit
  entity fields before retaining only the needed features. PostgreSQL and SQLite
  currently coexist and must remain supported unless product scope changes.
- rmcp defaults activate `server` and `macros` in addition to explicit client
  transports. The application is a client; investigate `default-features = false`
  with the necessary client/stdio/HTTP features and preserve all transports.
- Tokio uses `full`. Audit actual features and transitive feature unification
  before slimming it; an explicit list alone may not reduce the resolved graph.
- `axum-extra` had no direct references and was removed during implementation.
  The later exact-use audit found live `log::` calls; `log` remains a dependency.
- `sqlx-mysql` appears in Cargo.lock but not in the current active dependency
  inversion. Lockfile presence alone does not prove it is compiled.

### 4.3 Build settings must be evaluated by environment

`backend-rs/Dockerfile:12` caches dependencies with a dummy application. The warmup
build redirects stderr and ends with `true`, hiding failures. The real build at
line 23 propagates failure, so this is a cache/debuggability issue rather than a
silent successful production build.

Docker already uses mold and consistent RUSTFLAGS in both stages. Its fixed
configuration is `jobs=2`, `incremental=false`, `codegen-units=256`,
`debuginfo=0`, `opt-level=1` under `--release`. Jobs may be deliberately low for
memory limits; more jobs are not automatically better. `opt-level=1` overrides
normal release optimization and must be evaluated against runtime throughput.

CI already uses `Swatinem/rust-cache`. It runs check, test, and clippy; these
commands overlap but produce different kinds of artifacts. Do not remove quality
gates without preserving their coverage. Local dev already gets Cargo's default
incremental behavior; explicitly setting it to true alone provides no new benefit.

## 5. Readability and coupling findings

### 5.1 Migration/diagnostic metadata is executable Rust text

The lexical inventory finds **265 functions ending in `owner_contract`**. Their
estimated non-test bodies total **7,402 nonempty lines**, spread across 94 files.
This is about 5.7% of estimated non-test Rust text, not 5.7% of compile time.
Some are used only in test configurations; some feed live smoke/readiness APIs.

Extract descriptive, static source-map/rollback/probe metadata into versioned
manifests where possible, and retain a thin typed projection for consumers.
`include_str!` still invalidates the including crate on asset edits; external
files add deployment/versioning concerns. Dynamic safety checks and transactional
rules must stay executable. Existing smoke outputs and external tools are contracts.

### 5.2 Current module graph is not ready for arbitrary crate extraction

An intentionally partial scan of explicit `crate::services::...` references,
excluding estimated test regions, finds 91 service roots and 249 unique directed
edges. It omits aliases and relative imports and is not a complete call graph.

Verified examples include:

- `chapter_candidate_executor_default_dependency_service/default_dependency_owner.rs:5`
  imports a callback helper from the production adapter, while
  `chapter_candidate_executor_production_adapter_service.rs:14` imports default
  wiring. This creates a two-way module dependency.
- `chapter_generation_contract_prepare_service/chapter_story_packet_owner.rs:13`
  imports `build_project_long_term_goal` from wizard, while
  `wizard_service/outline_quality_owner.rs:14` imports runtime quality logic.
- The generation runtime root has 25 explicitly referenced peer service roots
  in this approximation. Its facade file alone does not represent its package size.

Move shared value types, pure policy, and neutral callback helpers downward before
extracting crates. Keep composition at the runtime boundary. Avoid replacing
every function with a trait: use a port only where a concrete dependency boundary
actually needs substitution.

### 5.3 JSON-heavy internal flows obscure invariants

JSON is appropriate for wire payloads, extensible snapshots, and provider output.
For stable internal flow, gradually introduce typed contexts for generation,
quality, retry decisions, and checkpoint patches. Convert at the boundary and
preserve existing field names and unknown-field behavior. Minimize repeated
cloning/conversion rather than building a second parallel model of every payload.

The executor already uses boxed dependency futures at
`chapter_candidate_executor_service/executor_owner.rs:51`. Do not blindly add more
boxing: inspect compiler timing first and balance monomorphization against runtime
allocation and dispatch. Existing generic test helpers are a separate cost.

## 6. Necessary comments

Prefer short module docs and comments that explain a non-obvious rule, failure
mode, or compatibility decision. Preserve the existing file's comment language;
use clear Chinese for new code where local conventions permit it.

Concrete locations and wording (the corresponding invariants now have comments
in the working tree; baseline line numbers below are reference locations):

```rust
// tasks/registry.rs:47, update_if
// 在同一次写锁持有期间检查并更新，避免检查通过后任务被其他协程改为终态。

// tasks/recovery.rs:219, recover_orphan_task
// 重启恢复只为仍活跃的任务写入失败诊断；可恢复性由策略决定，不能直接重放执行。

// snapshot_persistence_owner.rs:120, merge_chapter_generation_runtime_state
// 对象仅按顶层键合并，传入字段覆盖旧值；非对象整体替换，不做递归合并。

// snapshot_persistence_owner.rs:138, apply_optional_quality_field
// 字段缺省时保留现值；显式 null 清空，避免把重试清理误当作缺少更新。

// novel_autopilot/repository.rs:628, execution fence validation
// version 校验并发修改，epoch 隔离执行轮次；暂停或重试后拒绝旧轮次的迟到结果。
```

These examples explain observed behavior; the current comments use equivalent,
concise wording at the implementation boundaries.
At the repository write boundary, also document that a preliminary fence check
does not replace transactional/conditional validation at the actual mutation.
For long functions, first extract named stages and typed decisions, then comment
the remaining non-obvious ordering. Avoid comments repeating identifiers or the
entire migration history.

## 7. Roadmap and decision criteria

| Order | Work | Benefit sought | Gate / risk |
| --- | --- | --- | --- |
| P0 | Reproducible cold/warm/edit/test-compile timings and peak memory | Establish actual bottleneck | Separate Windows dev and Linux image builds |
| P1 | Audit rmcp/SeaORM/Tokio defaults; review unused direct deps; evaluate TLS/reqwest consolidation | Reduce dependency work and native toolchain surface | Preserve DB, MCP, CA/proxy/SSE behavior; toolchain compatibility |
| P1 | Expose cache warmup failures; explicit dev/release build policy; retain useful caches | More predictable builds | Keep deployment profile/resource trade-offs explicit |
| P2 | Extract inline test modules; isolate descriptive metadata from business logic | Improve navigation and reduce executable metadata boilerplate where safe | No claim that test relocation alone speeds release compilation |
| P2 | Type stable generation/quality/checkpoint contexts; centralize duplicated projections | Improve correctness and readability | Snapshot/API compatibility; no broad framework rewrite |
| P3 | Break verified cycles, then extract a few stable library crates | Reduce recurring invalidation and permit focused test binaries | Avoid one crate per service; compare before/after timings |
| P4 | Split heavy frontend screens along existing feature patterns; refresh stale architecture/spec references | Reduce reading context and maintenance cost | Preserve current lazy routes and facade compatibility |

Suggested initial crate candidates after dependency cleanup: contracts/pure
policy, persistence infrastructure, workflow/application, and a thin server
composition root. Introduce the first stable boundary only, measure it, and add
more only when the dependency graph and rebuild evidence justify them.

Success is measured with the same toolchain, target, profile, lockfile, hardware,
and feature set. Record median and variance over repeated runs. Include an empty
incremental build, a leaf business edit, and a shared contract edit. A focused
`cargo test <filter>` still compiles the complete current binary test target;
test filters reduce execution, not this crate's test compilation scope.

No numerical speedup is promised before the baseline. File splitting, comments,
and source line removal are different outcomes from reduced compiler work.

## 8. Analysis limits

- Baseline source counts predate the first implementation slice. See section 9
  for the current source inventory and validation status.
- All-target offline Cargo metadata could not complete because some platform
  packages are absent locally. The no-dependency target metadata and active Linux
  dependency tree succeeded; all-target package counts are intentionally omitted.
- Current source selection is reproducible; test-gated and owner-contract figures
  are estimates. A future AST-based analysis may refine them.
- The user confirmed preserving PostgreSQL, SQLite, and all existing MCP support.
  Dependency reduction will use explicit build configurations; existing default
  capabilities remain compatible. Each supported configuration must be verified
  independently rather than relying only on a full-feature build.

## 9. 已完成的优化与最终验收

### 9.1 依赖与编译边界

默认 feature 保留 `postgres + sqlite + mcp-http + mcp-stdio`，仅显式使用
`--no-default-features` 才裁剪。至少选择一种数据库；配置了未编译的数据库或
MCP 传输时，在边界返回含能力名称的错误，不静默降级，也不启动无效子进程。

- reqwest 对齐至 0.13，保留 native TLS、系统代理、charset、HTTP/2、JSON、
  stream、form、query；rmcp 改为 optional/client-only。
- SeaORM/Tokio 使用显式 features；移除 axum-extra 和 tracing JSON 支持，保留
  有实际调用的 log。SQLite 单独构建暴露的随机源依赖通过 argon2/std 显式归属。
- `crates/generation-contract` 拥有四个纯合同实现，仅依赖 serde/json/sha2/hex；
  原 service 路径继续 re-export。17 个合同测试只在库内运行，避免重复归属。
- callback 与 project-goal 共享函数下沉至中立模块，消除已确认的两处反向依赖。
- Windows MSVC 选用 rust-lld，解决观察到的 LNK1318；Docker 继续使用 mold 和
  原资源/优化策略，移除隐藏 warmup 错误的逻辑，复制 workspace crate 并使用 locked。
- CI 使用 workspace check/test/clippy，并独立检查、测试四种精简配置；各配置
  还运行密码哈希测试，防止随机盐功能再次依赖其他驱动间接启用。

Linux normal/build 活跃 package/version pairs（含 workspace 包）：

| 配置 | 基线/当前数量 |
| --- | ---: |
| 原默认完整配置 | 267 |
| 当前默认完整配置 | 247 |
| PostgreSQL，无 MCP | 237 |
| SQLite，无 MCP | 223 |
| PostgreSQL + MCP HTTP | 239 |
| PostgreSQL + MCP stdio | 243 |

默认图移除 21 个外部包版本对、新增 1 个本地 crate，净减少 20。
此数字不等于 rustc 调用次数或耗时降低比例。重现脚本为 `compare_dependencies.py`。

### 9.2 可读性、注释与兼容性

批量运行时 facade 从 6,085 行缩至 287 行，health 根文件从 5,080 行缩至
4,200 行；测试搬至相邻模块，不把此前已被 cfg(test) 排除的文本计算为生产编译收益。
四个前端 feature 模块承接响应清洗、生成输入/恢复、写作风格投影和任务选择器，
页面保留异步编排与 UI。已逐项审查 48 个迁移声明，保持原有语义。

静态 narrative-cleaner owner 元数据移至 JSON，保留现有投影。注释集中解释
registry 原子更新、孤儿任务恢复、快照顶层合并、缺省/null、version/epoch 写入栅栏、
callback 在 await 前释放锁等约束；没有逐行复述代码。

传输回归还发现中文 UTF-8 字符跨网络 chunk 时被提前 lossy 解码的问题。
OpenAI SSE 现在先积累字节，整行到齐后解码；中文 content/reasoning/工具参数测试
验证结果保持精确。HTTP/SSE 字段、存储快照和兼容 facade 未改格式。

最终源码清单包含 tracked 与非忽略 untracked 新文件：

| 范围 | 文件 | 物理行 | 非空行 |
| --- | ---: | ---: | ---: |
| Rust | 355 | 235,728 | 219,420 |
| 前端 src | 398 | 100,626 | 91,135 |
| 前端 E2E | 89 | 16,771 | 15,027 |
| 所选源码总计 | 1,128 | 466,375 | 423,562 |

Rust 相对基线增加 743 物理行，主要来自回归测试与配置边界；前端物理行减少主要
来自空行清理。文件搬迁、注释、行数变化分别评价，不能据此推导编译性能。
词法测试估算不解析任意 path 属性，不将最终 test/runtime 分项与初始比例直接比较。

### 9.3 重复构建测量

环境：Windows 11、Ryzen 9 9950X（16 核/32 线程）、约 47.6 GiB RAM、Rust/Cargo
1.92、MSVC target、Debug、debug info 0、jobs 4、LLD、完整默认 feature、offline/locked。
每类每版本 3 次；独立 target，第二组反转前后顺序。共 30 次构建全部成功，含恢复
构建；快照恢复 hash 核对通过。详见 `metrics/repeated-scenarios-v1/`。

| 场景 | 基线中位数 | 优化中位数 | 变化 |
| --- | ---: | ---: | ---: |
| target-cold | 79.380 s | 73.728 s | 减少 7.12% |
| 无改动 warm | 0.647 s | 0.513 s | 减少 0.134 s |
| leaf edit | 9.344 s | 9.041 s | 减少 3.24% |
| shared-contract edit | 9.118 s | 9.387 s | 增加 2.95% |

Cold 范围分别为 77.790–79.819 / 73.708–78.686 s；leaf 为
9.159–9.768 / 9.030–11.821 s。样本少且存在波动，不宣称所有增量编辑都会提速。
三次优化后 leaf edit 日志中的合同库均为 Fresh；三次共享合同编辑均重编库与应用，
证实边界有效，也证实共享输入变化仍使消费者失效。

这里的 cold 只指空 target，下载与 OS 缓存已热。测量快照早于后续兼容性测试、
CI 调整及 OpenAI SSE 字节解码生产修复；hash 记录标识了测量对象，7.12% 不能当作
最终源码逐字相同的精确收益，也不能归因于其中某一项修改。此前单次 12.9% 只保留
在原始日志中作为历史样本，重复中位数是本报告主要结果。

另行测得 workspace test --no-run 为 55.436 s，采样进程树峰值 RSS 4,085,432,320
bytes（使用已有依赖缓存）；它早于后续测试增补，不是测试执行时间或最终冷测试编译。

### 9.4 最终验证证据

| 验证范围 | 结果 | 日志（metrics/ 下） |
| --- | --- | --- |
| 默认 workspace | 库 17 passed；应用 2,128 passed / 1 ignored；0 failed | workspace-tests-final.log |
| PostgreSQL-only | 5 个 feature 测试通过 | postgres-feature-tests.log |
| SQLite-only | 6 个 feature 测试通过；另 10 个密码测试通过 | sqlite-feature-tests.log / sqlite-password-tests.log |
| PostgreSQL + MCP HTTP | 4 个 feature 测试通过 | mcp-http-feature-tests.log |
| PostgreSQL + MCP stdio | 4 个 feature 测试通过 | mcp-stdio-feature-tests.log |
| 真实 PostgreSQL 并发 CAS | 默认忽略项单独运行，1 passed | postgres-cas-test.log |
| 前端四个新纯模块 | 16 passed | frontend-model-tests.log |
| 前端六组相关回归 | 41 passed | frontend-targeted-tests.log |
| 最终 CI 契约 | 17 passed | final-ci-contract-tests.log |
| fmt / check / Clippy | 通过；Clippy correctness/suspicious 为阻断项 | final-clippy.log 等 |
| 前端 TypeScript / validators / lint / build | 通过 | frontend-final-lint.log / frontend-final-build.log |
| Linux Rust 1.88 workspace check/build | 通过，Cargo 分别报告 1m06s / 1m31s | linux-check.log / linux-build.log |
| Linux ELF / 动态库 | x86-64 PIE；所有 ldd 库可解析 | linux-artifact.log |

默认套件包含 MCP HTTP/stdio 的真实本机握手、工具、结果映射、缓存、用户隔离、
错误指标和断开；stdio 还验证环境传递。六个 OpenAI 传输测试覆盖实际客户端同步
请求/认证/中文、SSE、JSON fallback、429，以及 reqwest builder 的本机 proxy/CA。
后两项不表示生产 Provider 新增了用户配置入口。TLS 使用明确公开的 localhost
测试证书，不修改 OS trust，不调用真实外部 Provider。

真实 PostgreSQL 18 使用本任务新初始化的 loopback cluster 和独立数据库，未访问
用户既有数据库。忽略的并发测试被明确单独执行，不能把默认 ignored 当作已运行。
四个精简配置此前也分别完成生产 cargo check，并实际编译和运行上述专项测试。

Linux 是 WSL Ubuntu 内真实 Rust 1.88 构建及链接，不是 Docker 镜像构建。Docker
Desktop 启动因 Inference manager 的 dockerInference 文件不可访问而失败；未重置
Docker、未改系统设置。镜像完整构建仍需在可用 daemon 环境验证。

已知非阻断提示：Clippy 三个既有建议（inspiration 两处参数数、prompt 一处
manual_strip）；Linux 1.88 既有 file.unlock 名称碰撞提示；Vite vendor chunk cycle。
未在此次兼容重构中顺带改写这些无关实现。

### 9.5 后续路线与完成边界

本次分析、第一批兼容优化、注释和独立 feature/runtime 验收已完成。
后续优先级仍为：稳定 quality/retry/checkpoint 类型、逐项分类 owner 元数据、
拆分大页面编排 hook、依据真实编辑测量决定下一条 crate 边界。
这些是长期路线，不属于本次已完成代码；不建议仅为减小单文件行数继续拆 crate。
Docker 镜像复验是当前环境留下的明确验证项。

全部改动保留于工作区，未提交、推送或创建分支；用户原有未跟踪文件保留。
详见任务根目录 `acceptance-audit.md` 的逐项验收。

## References

- Cargo profiles: https://doc.rust-lang.org/cargo/reference/profiles.html
- Cargo build performance: https://doc.rust-lang.org/cargo/guide/build-performance.html
- Cargo timings: https://doc.rust-lang.org/cargo/reference/timings.html
- Raw results: `source_inventory.json`, `dependency_inventory.json`.
