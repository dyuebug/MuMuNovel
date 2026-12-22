# Python 迁移、测试与运维支撑

[项目入口](../CLAUDE.md) · [Rust 后端](../backend-rs/CLAUDE.md) · [数据库设计](../docs/08-数据库设计.md)

生产 HTTP、SSE、AI 调度与迁移执行由 Rust 负责。该目录仍有部署所需资产。新业务实现放入对应 Rust 用例。

| 目录 | 用途 | 维护要求 |
| --- | --- | --- |
| `alembic/postgres/`、`migrator_app/` | PostgreSQL 历史修订与测试元数据 | 核对修订映射及兼容测试。SQLite Alembic 已退役 |
| `scripts/init_postgres.sql` | Compose 数据库初始化挂载 | 保留初始化与版本迁移的区别 |
| `tools/`、`tests/test_tools/` | 运维、冒烟测试与工具回归 | 改动时追踪部署和 CI 调用方 |
| `tests/test_support/`、`tests/test_api/`、`tests/test_services/` | 历史行为和测试适配 | 只用于行为对照与必要回归，不能证明生产 Rust 路由可用 |
| `static/` | 默认 Vite 构建目录，部署后由 Rust 提供 | 确认输出目录可重建，避免混放用户数据 |

[本机发布验收](../docs/architecture/release-workload.zh-CN.md)使用独立 Python 3.12 环境与 [requirements-workload.txt](requirements-workload.txt)。[运行器](tools/run_release_workload.py)只启动隔离资源，通过网关调用真实 Rust 接口。对应回归位于 [tests/test_workload](tests/test_workload/test_release_workload.py)。

## 验证与退役评估

在隔离 Python 3.11 环境中，从仓库根目录执行以下命令，参照[后端 CI](../.github/workflows/backend-ci.yml)使用独立测试数据库。

```sh
cd backend
python -m pip install -r requirements-migrator.txt -r requirements-test.txt
python -m pytest tests/test_tools
```

单项评估记录调用方、输入数据、独有断言、Rust 等价用例、运维依赖及回退方式。补齐缺失的验证后，单独评审兼容性清理。不能仅因某项测试未在默认 CI 中执行而删除，也不要改写迁移历史以缩减行数。

批量失败终态由 Rust 投影定义。调整读模型或运维探针时同步核对 [共用样本](tests/test_tools/batch_terminal_cases.json) 和 [对照测试](tests/test_tools/test_batch_terminal_alignment.py)，历史投影只供回归。
