# MuMuNovel 文档导航

先按目的选入口。[架构与优化路线](architecture/evolution.zh-CN.md)区分当前实现与后续改进，记录任务状态来源和分阶段验收条件。运行配置以 [Compose](../docker-compose.strangler.yml) 和[根 README](../README.md) 为准。

| 想做什么 | 阅读顺序 |
| --- | --- |
| 第一次运行 | [项目概览](01-项目概览.md) → [环境搭建](02-环境搭建.md) → [快速开始](03-快速开始.md) |
| 修改代码 | [开发工具](04-开发工具.md) → [代码结构](05-代码结构.md) → [后端开发](06-后端开发.md)或[前端开发](07-前端开发.md) |
| 发布与排障 | [数据库设计](08-数据库设计.md) → [部署指南](09-部署指南.md) → [常见问题](10-常见问题.md) |
| 调整章节生成 | [生成运行时](12-novel-quality-runtime-architecture.zh-CN.md) · [章节 API](architecture/chapter-api-gateway-seams.zh-CN.md) · [生成弹窗回归](generation-modal-regression-checklist.md) · [渲染排查](chapter-render-profile-checklist.md) |
| 调整前端与模型接入 | [服务层约定](architecture/frontend-service-layer-conventions.zh-CN.md) · [界面规范](../DESIGN.md) · [模型列表集成](../INTEGRATION_GUIDE.md) · [速查](../QUICK_REFERENCE.md) · [实现说明](../IMPLEMENTATION_SUMMARY.md) |
| 验证行为 | [登录回归](14-auth-login-regression-checklist.zh-CN.md) · [提示词验收](11-第三版提示词融合验收.md) · [推理面板](23-model-reasoning-content-stream-panel-acceptance.zh-CN.md) |
| 构建和维护 | [Rust 能力组合](../backend-rs/BUILDING.md) · [前端构建](../frontend/README.md) · [产物归档](13-project-structure-governance.zh-CN.md) · [本地清理](maintenance/project-cleanup.md) |

## 维护文档时

- 修改路由、数据格式或任务状态时，同时核对[后端约定](../backend-rs/CLAUDE.md)、[前端约定](../frontend/CLAUDE.md)、[支撑工具](../backend/CLAUDE.md)和对应回归清单。
- 架构取舍集中写在路线文档。操作指南给出当前可用路径与验证方式，记录计划时注明尚未实施。历史发布说明、阶段验收和原始数据保留当时结论。
- 更新本索引中的相对链接，检查 UTF-8 编码、命令执行目录和截图脱敏。代码相关规范见 [Rust](../.trellis/spec/backend/index.md)、[前端](../.trellis/spec/frontend/index.md)及[跨层检查](../.trellis/spec/guides/index.md)。

## 方案与历史证据

下列资料解释过去的选择。旧路由、Python 服务、阶段开关、回滚指令和验收结果仅适用于对应版本。发布时重新验证当前代码。历史评审的通过结论不覆盖新改动。

### 产品与质量提案

- [11 - Novel Generation Quality Roadmap](11-novel-quality-roadmap.md)
- [11 - 小说生成质量优化路线图（中文版）](11-novel-quality-roadmap.zh-CN.md)
- [15 - ainovel-cli 对比分析与 MuMuNovel 优化路线](15-ainovel-cli-comparison-and-mumunovel-optimization.zh-CN.md)
- [叙事规则 DSL 标准库 v1.1](DSL_Standard_Library_v1.1.md)
- [MuMuAINovel 架构优化方案 - 基于《写书方法论》](architecture/架构优化方案_基于写书方法论.md)
- [Claude + Notion + Mintlify 融合设计提示词](claude-design-md-codex-prompt.zh-CN.md)
- [小说创作操作系统：完整方案文档 v1.0](小说创作操作系统_完整方案_v1.0.md)
- [小说创作操作系统：成果方案合集（最接近落地）](方案合集_最接近落地_v1.0.md)

### 阶段决策与验收

- [16 - R0.1 PostgreSQL Auth Schema Compatibility 授权与实施证据包](16-r0.1-auth-schema-authorization-package.zh-CN.md)
- [17 - R0.2 本地 PostgreSQL + Rust + Playwright 真实 E2E 证据](17-r0.2-local-real-e2e-evidence.zh-CN.md)
- [18 - R0.3 GitHub Runner 本地合同与采证准备](18-r0.3-local-runner-contract-evidence.zh-CN.md)
- [G1 统一契约门禁审查报告](19-g1-contract-gate-review.zh-CN.md)
- [R7 Controlled Autopilot MVP 最终验收评审](20-r7-controlled-autopilot-mvp-acceptance-review.zh-CN.md)
- [G2 Autopilot Safety Gate Review（2026-07-16）](21-g2-autopilot-safety-gate-review.zh-CN.md)
- [MuMuNovel 优化路线完成审计（R0.1–R9）](22-mumunovel-optimization-route-completion-audit.zh-CN.md)

### 迁移、发布与交付记录

- [后端重构变更清单（2026-04-21）](architecture/backend-refactor-change-inventory-2026-04-21.zh-CN.md)
- [后端重构提交批次建议（2026-04-21）](architecture/backend-refactor-commit-batches-2026-04-21.zh-CN.md)
- [后端重构里程碑总结（2026-04-21）](architecture/backend-refactor-milestone-summary-2026-04-21.zh-CN.md)
- [后端重构分阶段命令清单（2026-04-21）](architecture/backend-refactor-staging-commands-2026-04-21.zh-CN.md)
- [编码治理交付总结（2026-04-22）](architecture/encoding-governance-delivery-summary-2026-04-22.zh-CN.md)
- [前端重构变更清单（2026-04-21）](architecture/frontend-refactor-change-inventory-2026-04-21.zh-CN.md)
- [前端重构提交批次建议（2026-04-21）](architecture/frontend-refactor-commit-batches-2026-04-21.zh-CN.md)
- [前端重构里程碑总结（2026-04-21）](architecture/frontend-refactor-milestone-summary-2026-04-21.zh-CN.md)
- [前端重构分阶段命令清单（2026-04-21）](architecture/frontend-refactor-staging-commands-2026-04-21.zh-CN.md)
- [重构最终交付总结（2026-04-21）](architecture/refactor-final-delivery-summary-2026-04-21.zh-CN.md)
- [重构团队发布说明 / MR 备注（2026-04-21）](architecture/refactor-team-release-note-2026-04-21.zh-CN.md)
- [Rust Phase 2 运行时收口总结（2026-05-17）](architecture/rust-phase2-runtime-hardening-summary-2026-05-17.zh-CN.md)
- [Rust Phase 5 P0 route-group rollback runbook（2026-05-19）](architecture/rust-phase5-p0-route-group-rollback-runbook-2026-05-19.zh-CN.md)
- [Rust Phase 5 P1 route-group rollback runbook（2026-05-20）](architecture/rust-phase5-p1-route-group-rollback-runbook-2026-05-20.zh-CN.md)
- [Rust / Python API parity matrix（2026-05-19）](architecture/rust-python-api-parity-matrix-2026-05-19.zh-CN.md)
- [Rust route-group ownership and cutover checklist（2026-05-19）](architecture/rust-route-group-ownership-and-cutover-checklist-2026-05-19.zh-CN.md)
- [Rust 运行时热点表字段级差异矩阵（2026-05-17）](architecture/rust-runtime-table-field-matrix-2026-05-17.zh-CN.md)
- [Rust Schema Ownership 审计（2026-05-17）](architecture/rust-schema-ownership-audit-2026-05-17.zh-CN.md)
- [Rust Strangler 重构规划（2026-05-17）](architecture/rust-strangler-refactor-plan-2026-05-17.zh-CN.md)
- [MuMuNovel v1.3.8 发布公告](releases/v1.3.8.md)
- [MuMuNovel v1.3.9 发布公告](releases/v1.3.9.md)
- [仓库命名与品牌残留审计（2026-03-25）](repo-brand-audit-2026-03-25.md)
