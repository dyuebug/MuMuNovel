# Design: Durable Human Decision Audit and Timeline

## Architecture and Boundaries

本变更在现有 Durable Novel Autopilot 聚合内增加一种只读历史事实，不复用
`autopilot_invocation_audits`，也不把审计记录变成调度、重放或恢复依据。

```text
POST /decision
  -> owner/status/version/candidate validation
  -> one DB transaction
       optional guidance update
       Run CAS transition
       immutable human-decision insert
  -> commit
  -> existing task scheduling / schedule-failure fallback

GET /steps
  -> owner-scope Run
  -> Step list + safe human-decision projection
  -> frontend stable time merge
  -> one chronological table
```

## Persistence Model

新增 `novel_autopilot_human_decisions`：

| Field | Purpose |
| --- | --- |
| `id VARCHAR(36)` | UUID primary key |
| `run_id VARCHAR(36)` | Run FK，Run 删除时级联删除 |
| `actor_user_id VARCHAR(100)` | 内部审计 actor，不对前端暴露 |
| `source_step_id VARCHAR(36) NULL` | 决定发生时的最新相关 Step；允许 Run 级 gate |
| `decision VARCHAR(32)` | `accept/retry/repair/stop` |
| `guidance_digest VARCHAR(128) NULL` | 仅证明 guidance 存在与一致性，不存原文 |
| `run_version_before/after BIGINT` | CAS 与事件顺序证据 |
| `run_epoch_before/after BIGINT` | 调度 fence 变化证据 |
| `created_at TIMESTAMP` | UTC by convention |

索引：`(run_id, created_at, id)` 支持稳定历史读取。不要对 `(run_id, version_before)` 建立
唯一约束；每个成功 CAS 自然产生不同 version，数据库事务和 CAS 已负责排重，额外唯一约束
会把未来合法的同版本审计扩展变成隐式协议。

Alembic PostgreSQL revision 与 Rust executable migration catalog 同步增加，新的 revision 以前一
head `20260807_autopilot_retry_backoff` 为依赖。SeaORM 增加独立 entity 并在 `models/mod.rs`
注册。

## Transaction Contract

新增 repository command 专门处理 human decision，不在 API 中按“update guidance ->
transition -> insert audit”分三次提交。

事务内顺序：

1. owner-scope 读取当前 Run，校验 `expected_version` 和 `waiting_human`。
2. 使用 API 已完成的决定特定前置校验结果；Accept 无候选时在事务前即失败且不写审计。
3. 如带 guidance，更新 private snapshot 和 digest，但不单独提交。
4. 按现有 `transition_owned` 语义更新 Run：Accept/Retry/Repair -> `queued`，Stop ->
   `cancelled`；保留 epoch/version、active scope、cursor 和时间字段规则。
5. 以更新前后 Run fence 和决定发生时的最新 Step 写入审计。
6. 提交后返回更新后的 Run；任务调度仍在事务外执行。

若事务中任一步失败，全部回滚。任务调度失败发生在决定已被接受之后，因此保留审计，
并沿用现有 best-effort 回退到 `waiting_human`；这条记录描述“用户提交的决定”，不声称
后续任务成功。

## API Contract

保持现有 `GET .../steps` 的 `items` 不变，增加：

```json
{
  "items": [],
  "human_decisions": [
    {
      "id": "uuid",
      "decision": "accept",
      "source_step_id": "uuid-or-null",
      "run_version_before": 17,
      "run_version_after": 18,
      "run_epoch_before": 3,
      "run_epoch_after": 4,
      "has_guidance": false,
      "created_at": "2026-08-07T03:58:33Z"
    }
  ]
}
```

这是向后兼容的增量字段。API 不返回 `actor_user_id`、`guidance_digest` 或内部/private
snapshot。历史 Run 返回空数组。读取必须先完成现有 project/Run owner scope 校验。

## Frontend Data Flow

- `NovelAutopilotStepListResponse` 增加 `human_decisions`，Workbench reducer/state 同步保存。
- `StepTimeline` 接收 Step 和人工决定，转换为 discriminated union row。
- Step 时间使用现有完成时间优先级；人工决定使用 `created_at`。按时间、事件类型稳定排序，
  避免同毫秒渲染抖动。
- 人工行显示：事件“人工决定”，状态“已提交”，动作“接受候选/重试/返修/停止”。
- `source_step_id` 命中 Step 时复用章节、尝试和 Step Tooltip；找不到时章节/尝试显示 `—`。
- 将“质量决定”列调整为“决定 / 动作”，Step 行保持现有标签，人工行显示人工动作。

## Compatibility and Migration

- decision POST 请求/响应不变。
- Step `items` 数组不变；新增字段对旧客户端可忽略。
- 新前端面对旧后端缺失字段时使用 `?? []`，支持滚动部署。
- 迁移只新增表和索引，不回填历史数据，不猜测旧日志中的决定类型。
- downgrade 仅删除新表；生产迁移仍遵循现有 upgrade-only 运维约束。

## Privacy and Security

- actor 仅持久化用于内部审计，API 不投影。
- guidance 仅保存 digest；前端只得到 `has_guidance`。
- 不记录正文、Prompt、reasoning、provider/model、凭据、URL 或原始错误。
- owner scope 先于审计查询，避免通过空/非空结果探测其他项目。

## Rollback

- 应用回滚到旧版本时会忽略新表，现有状态机继续工作。
- 若前端单独回滚，新增 API 字段被忽略。
- 若后端单独回滚，新前端用空数组兼容，不阻断 Run 操作。
- 不通过删除历史审计来回滚业务状态；必要时仅回滚应用代码并保留表。

## Trade-offs

- 选择独立人工决定表，而不是伪造 Step：避免把用户动作计入模型尝试、质量失败或预算。
- 选择扩展 Step history 响应，而不是新增 endpoint：减少请求和路由面，保持时间线上下文聚合。
- 不记录调度结果到同一事件：决定审计只表达用户动作，现有 Step/Run 状态继续表达执行结果。
