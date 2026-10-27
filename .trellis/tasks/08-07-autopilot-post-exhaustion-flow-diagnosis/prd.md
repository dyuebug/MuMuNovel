# 修复 Autopilot 人工决定审计与时间线缺口

## Goal

为 Durable Novel Autopilot 增加持久化、可追溯且不泄露创作内容的人工决定审计，
并在 Workbench 时间线中按实际发生顺序展示“接受候选 / 重试 / 返修 / 停止”事件，
消除人工复核后看似由后台自行续跑的误导，同时保持现有状态机、预算门禁和调度语义不变。

## User Value

- 用户能够解释 Run 为什么从 `waiting_human` 继续到后续步骤。
- 运维和排障能够区分系统自动路由与人工操作，不再依赖反推 HTTP 日志。
- 人工决定在服务重启后仍可查询，且不会持久化正文、提示词或 guidance 原文。

## Confirmed Facts

### 2026-08-07 事件链

数据库时间为 UTC，括号内为 Asia/Shanghai：

- `03:21:22`（`11:21:22`）：生成第 3 次耗尽；Step
  `7598a564-e923-40cb-a919-05830c05a7b6` 为 `skipped/manual_review`，错误码
  `chapter_generation_attempts_exhausted`。
- `03:58:27`（`11:58:27`）：第一次
  `POST /runs/43ef1f05-47c7-4548-9cbe-29aa67084379/decision` 返回 200；随后触发
  `novel_autopilot_step_attempts_exhausted` 预算门禁。请求正文没有被记录，因此不能把
  这次决定断言为 `retry` 或 `repair`。
- `03:58:33`（`11:58:33`）：第二次 decision POST 返回 200；候选 `7598...` 变为
  `accepted`，质量决定变为 `accept`，第 1 章写入 3041 字并变为 `completed`；随后创建
  Chapter Analyze Step。
- `03:59:47`（`11:59:47`）：章节分析完成，决定 `auto_repair`，错误码
  `chapter_analysis_auto_repair`。
- `04:00:56`、`04:02:21`、`04:02:56`：章节返修第 1、2 次重试，第 3 次进入
  `manual_review`，错误码 `chapter_repair_manual_review`。

当前 Run `43ef1f05-47c7-4548-9cbe-29aa67084379` 为 `waiting_human`，`epoch=2`、
`version=39`、`completed_chapters=1`、`total_word_count=3041`。当前返修候选
`f8707cba-d3a6-4bbe-a325-8285130c4d52` 为 `waiting_human/manual_review`，2572 字。

### Root Cause

- 后台没有越过人工门禁。`submit_decision` 只允许 `waiting_human` Run 提交决定，人工
  Accept 被协调器消费并提交候选后，facts/router 才产生 Chapter Analyze。
- 现有 `autopilot_invocation_audits` 属于一次性模型调用审计；该项目在目标 Run 上没有
  对应记录，也不应把它复用为人工工作流决定历史。
- 当前页面时间线只渲染 `novel_autopilot_step_runs`。人工 decision POST 没有独立的
  durable 记录，因此 `11:21:22` 到 `11:59:47` 看起来像系统自行续跑。

## Requirements

### Durable Audit

- 每次被 API 接受的 `accept`、`retry`、`repair`、`stop` 决定必须写入独立、不可变的
  Run 级人工决定记录。
- 人工决定记录与对应的 Run CAS 状态变更必须在同一数据库事务中提交；任一失败均不得
  留下部分状态。
- 审计记录关联 `run_id`、actor、决定类型、决定前后 Run version/epoch、可选来源 Step、
  guidance 摘要存在性和 UTC 时间。
- 不记录 guidance 原文、章节正文、Prompt、reasoning、API key、原始请求/响应或原始错误。
- 非法状态、过期 version、Accept 无候选等被拒绝请求不得创建“已接受决定”记录。
- 连续两次合法 decision POST 必须保留两条独立记录；重复或过期请求不得伪造记录。

### API Contract

- owner-scoped Step history API 以向后兼容的增量字段返回人工决定事件。
- API 只投影显示所需白名单：事件 ID、decision、来源 Step ID、前后 version/epoch、
  `has_guidance`、`created_at`；不得返回 actor 或 digest。
- PostgreSQL `timestamp without time zone` 继续按 UTC 解释，并输出带 `Z` 的 RFC3339。
- 非 owner 仍按现有项目/Run scope 返回 404，不得泄露审计是否存在。

### Workbench Timeline

- 时间线合并 Step 与人工决定事件，并按实际时间稳定排序。
- 人工事件明确显示“接受候选 / 重试 / 返修 / 停止”，状态显示“已提交”，不伪装成
  模型质量决定或新的 Step 尝试。
- 若来源 Step 可用，沿用其章节、尝试和 Step 上下文；缺失时安全退化为 Run 级事件。
- 保留现有 Step Key Tooltip、章节格式、尝试次数、错误码和本地时区显示行为。

### Compatibility

- 不改变 decision 请求格式、现有响应字段、状态迁移、预算计算、候选提交或调度顺序。
- 新字段和新表为增量变更；历史 Run 没有人工决定记录时返回空数组，页面继续正常展示。
- 后台任务调度失败继续使用现有回退到 `waiting_human` 的行为；已接受决定记录不得因调度
  失败而丢失或被改写。

## Acceptance Criteria

- [x] 生成第 3 次耗尽后，时间线停在人工复核，直到出现一条人工决定事件。
- [x] Accept 事件显示在耗尽 Step 与后续 Chapter Analyze 之间，并能解释续跑原因。
- [x] Retry/Repair 后再次进入人工复核，再提交 Accept 时，两条事件都按时间保留。
- [x] Stop 决定被持久化且 Run 进入 `cancelled`，不创建后台 Tick。
- [x] 决定、guidance 更新（如有）、Run CAS 和审计写入具有原子性。
- [x] 非法状态、stale version、Accept 无候选不会产生审计记录。
- [x] owner 能读取安全投影；非 owner 不能读取；响应不含 actor、digest 或创作内容。
- [x] 历史 Run 无审计数据时，API 返回空事件数组，现有时间线无回归。
- [x] Rust API/repository/migration metadata 测试、前端 type/build/lint 和聚焦 Playwright
  回归通过；若本机链接器阻塞，必须如实记录编译与未执行边界。

## Out of Scope

- 改变生成、分析、返修、预算或人工门禁的状态机语义。
- 补造 2026-08-07 已发生但请求正文缺失的人工决定类型。
- 将人工决定历史设计成重放、恢复或撤销机制。
- 展示 actor 身份、guidance 原文或创作内容。
- 修改或重置当前 Run、候选、章节或用户数据。

## Open Questions

- 无。用户已批准把诊断任务扩展为可观测性修复；进入实现前仍需审阅本任务的最终
  `design.md` 与 `implement.md`。
