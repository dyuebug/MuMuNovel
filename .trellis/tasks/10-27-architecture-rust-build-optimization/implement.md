# 执行计划与最终状态

## 状态

本次分析与约定的第一批实现已完成，验收证据见 `acceptance-audit.md`。
当前会话没有 update_plan 工具，使用本文件追踪进度。所有改动保留在工作区。
未执行 Git commit/push/创建分支；未运行会自动提交的 Trellis archive/journal。

## 已完成步骤

1. [x] 加载 Trellis 与 backend/frontend specs；获得建任务、规划及开发授权。
2. [x] 固化原始源码、运行架构、依赖图与用户确认的完整默认能力。
3. [x] 显式 DB/MCP features、依赖收敛、SQLite RNG 独立归属、LLD/Docker 修正。
4. [x] 抽取一个 generation-contract 库与合同测试；保留兼容 re-export。
5. [x] 下沉共享 helper、外置选定测试与静态元数据、补充不变量中文注释。
6. [x] 抽取四个前端纯模型/选择器，保留页面交互编排。
7. [x] 完成 30 次隔离构建测量，区分 cold/warm/leaf/shared-contract。
8. [x] 执行完整 workspace、四种 feature、真实 PG、SQLite/MCP/OpenAI 回归。
9. [x] 通过前端 16+41 项回归、TypeScript、validators、lint、production build。
10. [x] 通过 Linux Rust 1.88 workspace check/build、ELF 和动态库核验。
11. [x] 更新 workspace/feature CI、构建合同 spec、源码清单、报告与逐项验收。

## 验证结果

| 检查 | 最终结果 |
| --- | --- |
| Rust default workspace | 库 17；应用 2,128 passed / 1 ignored；0 failed |
| 单独真实 PostgreSQL CAS | 1 passed；新初始化隔离 cluster/DB |
| postgres / sqlite / postgres+HTTP / postgres+stdio | feature 测试分别 5 / 6 / 4 / 4 passed |
| SQLite-only 密码哈希 | 10 passed，含真实随机盐生成 |
| OpenAI 与 MCP 传输 | 默认套件中真实 localhost fixture 回归通过 |
| 最终 CI 契约 | 17 passed |
| fmt / check / Clippy | 通过，三个既有 Clippy 建议不阻断 |
| 前端回归 | 新纯模型 16 + 六组相关回归 41 passed |
| TypeScript / validators / lint / build | 通过；既有 vendor chunk cycle 提示 |
| Linux Rust 1.88 | check/build 成功；ELF/ldd 成功 |
| Docker 镜像 | daemon 启动失败，未完成镜像构建；明确保留环境限制 |

实际命令、日志、测量环境与适用范围见 `research/metrics/` 和报告第 9 节。
独立 feature 测试并非四次完整套件；PG 忽略项是另外明确执行的测试。

## 构建结果解释

完整默认 target-cold 中位数 79.380→73.728 秒（减少 7.12%，各 n=3）。
leaf edit 9.344→9.041 秒，存在波动；共享合同修改 9.118→9.387 秒（增加 2.95%）。
合同库在三次应用叶子修改均为 Fresh，共享合同改变仍重编库及消费者。
测量快照早于后续 CI、测试及生产 SSE UTF-8 修复，不能称最终源码逐字一致的收益。
不把外置 cfg(test) 或空行清理的行数视为编译提速。

## 后续架构路线（本次交付之外）

以下保持为建议，未标为已实现：

- [ ] 稳定 quality/retry/checkpoint 内部类型；保留 JSON 边界和缺省/null 语义。
- [ ] 逐项分类 owner-contract 的 live/test/tool 消费者，再分批转移静态元数据。
- [ ] 拆分 Outline/Inspiration/Chapters/Generator 编排 hook 与展示组件。
- [ ] 依据真实叶子/共享编辑测量决定 persistence/workflow/server 的下一条 crate 边界。
- [ ] 在可用 Docker daemon 环境完成镜像构建；按消费者评审刷新旧 Python spec。

每项按单模块、兼容 facade、小步回退推进。增加 crate 前需证明收益；不一服务一库。

## 自检与收尾

- 可维护性：新增纯库和中立 helper，注释解释并发、恢复、快照与字节边界。
- 测试：迁移实现保持语义；新增模型、feature 与传输回归，最终 workspace 通过。
- 性能：明确样本/方差和退化场景；不混用 Linux 与 Windows 构建数据。
- 安全/兼容性：本机 fixture 和独立 PG，不用真实 Provider 或用户数据库；公开测试 CA
  不进入 OS trust；默认保留两种 DB 和两种 MCP。
- 用户原有未跟踪文件保持；隔离 PG 已停止，缓存/数据保留；没有活动编译任务。
