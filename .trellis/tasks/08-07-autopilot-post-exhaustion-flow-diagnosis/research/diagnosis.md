# Autopilot 生成耗尽后续跑诊断

## 结论

目标 Run 的状态机行为符合当前设计。生成尝试耗尽后 Run 进入 `waiting_human`；之后存在
两次成功的 decision POST，其中第二次可由候选状态、章节提交时间和后续调度确认是
Accept。Accept 提交候选后，facts 产生 `pending_analysis`，router 才调度章节分析。

真正缺口是人工决定没有 durable audit，Workbench 时间线又只查询和渲染 Step，导致
人工决定在页面上不可见。

## 运行证据

| UTC | Asia/Shanghai | 证据 |
| --- | --- | --- |
| 2026-08-07 03:21:22 | 11:21:22 | Generate attempt 3 `skipped/manual_review`，`chapter_generation_attempts_exhausted` |
| 2026-08-07 03:58:27 | 11:58:27 | 第一次 decision POST 200，随后命中 Step attempt 预算门禁；请求决定类型未知 |
| 2026-08-07 03:58:33 | 11:58:33 | 第二次 decision POST 200；候选 accepted，第 1 章 completed/3041 字 |
| 2026-08-07 03:59:47 | 11:59:47 | Analyze 完成并返回 `auto_repair` |
| 2026-08-07 04:02:56 | 12:02:56 | Repair attempt 3 进入 `manual_review` |

当前 Run：

```text
run_id=43ef1f05-47c7-4548-9cbe-29aa67084379
status=waiting_human
epoch=2
version=39
completed_chapters=1
total_word_count=3041
last_error_code=chapter_repair_manual_review
```

## 代码证据

- `backend-rs/src/api/novel_autopilot_runs.rs:365`：人工决定入口。
- `backend-rs/src/api/novel_autopilot_runs.rs:375`：只允许 `waiting_human` Run。
- `backend-rs/src/api/novel_autopilot_runs.rs:408`：决定驱动 queued/cancelled 转移与任务创建。
- `backend-rs/src/services/novel_autopilot/coordinator.rs:201`：协调器消费人工决定。
- `backend-rs/src/services/novel_autopilot/chapter_repository.rs:620`：候选校验、正文提交和 Run 进度更新。
- `backend-rs/src/services/novel_autopilot/facts.rs:163`：已接受正文且无分析时产生 `pending_analysis`。
- `backend-rs/src/services/novel_autopilot/router.rs:229`：路由为 Chapter Analyze。
- `backend-rs/src/services/novel_autopilot/chapter_analysis_repository.rs:102`：AutoRepair 结果持久化。
- `frontend/src/features/novel-autopilot/NovelAutopilotWorkbench.tsx:888`：用户动作调用 `submitDecision`。
- `frontend/src/features/novel-autopilot/NovelAutopilotWorkbench.tsx:922`：页面只传 Step 给时间线。

## 证据限制

- `autopilot_invocation_audits` 对目标项目为 0 行。
- 当前日志没有记录 decision 请求正文；第一次 POST 的决定类型不能可靠恢复。
- 独立浏览器没有用户登录态，未输入凭据，也未触发任何状态变更。
- 运行窗口内 Nginx、Rust 服务和 PostgreSQL 均健康。
