# Rust 生产后端

从 [main.rs](src/main.rs) 区分 HTTP 服务、发布预检与迁移命令。运行时组合在 [api/router.rs](src/api/router.rs)，生产部署方式见[部署指南](../docs/09-部署指南.md)。

## 选择修改位置

从 [API 模块](src/api/mod.rs) 和 [业务模块](src/services/mod.rs) 查找领域。以章节为例，路由在 [api/chapters](src/api/chapters/mod.rs)，业务在 [services/chapters](src/services/chapters/mod.rs)。文件名使用领域内的职责名，如 `batch_generation/read_context.rs`。模块级测试辅助代码放在最近的共同父模块，保留 `#[cfg(test)]`。

- 协议转换、身份提取和 HTTP 错误映射放在 `src/api/`。保留客户端已使用的状态码、字段与事件顺序。
- 业务规则和事务归 `src/services/` 对应用例。优先私有函数或业务内模块，确认语义一致后再共享。稳定的生成契约在 [generation-contract](crates/generation-contract/src/lib.rs)。
- `src/models/` 对应数据库模型。迁移执行在 [migrations.rs](src/services/system/migrations.rs)。避免启动时隐式修改表结构。
- `src/tasks/` 管理通用任务。本地快照和 PostgreSQL 共享模式分别验证，改动共享模式时运行 `postgres_shared_background_task_lifecycle`。批量章节和自动创作另有数据库记录，修改前阅读[任务状态与恢复](../docs/architecture/evolution.zh-CN.md)。
- `src/ai/` 与 `src/mcp/` 隔离外部能力。修改重试前核对请求计费、取消和写入幂等性。

## 验证

按[后端开发](../docs/06-后端开发.md)运行目标测试和工作区检查。可选能力分开构建，见[构建矩阵](BUILDING.md)。涉及数据库版本竞争时补充真实 PostgreSQL 验证，涉及 SSE 时回归订阅断开、终态和页面恢复。区分已运行检查与待验证场景。
