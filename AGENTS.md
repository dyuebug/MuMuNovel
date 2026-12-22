<!-- TRELLIS:START -->
# Trellis Instructions

These instructions are for AI assistants working in this project.

This project is managed by Trellis. The working knowledge you need lives under `.trellis/`:

- `.trellis/workflow.md` — development phases, when to create tasks, skill routing
- `.trellis/spec/` — package- and layer-scoped coding guidelines (read before writing code in a given layer)
- `.trellis/workspace/` — per-developer journals and session traces
- `.trellis/tasks/` — active and archived tasks (PRDs, research, jsonl context)

If a Trellis command is available on your platform (e.g. `/trellis:finish-work`, `/trellis:continue`), prefer it over manual steps. Not every platform exposes every command.

If you're using Codex or another agent-capable tool, additional project-scoped helpers may live in:
- `.agents/skills/` — reusable Trellis skills
- `.codex/agents/` — optional custom subagents

Managed by Trellis. Edits outside this block are preserved; edits inside may be overwritten by a future `trellis update`.

<!-- TRELLIS:END -->

## 代码优化前的阅读顺序

进行代码优化时，优先按以下顺序阅读四份文档，建立项目上下文。

1. [架构与优化路线](docs/architecture/evolution.zh-CN.md) — 区分当前行为与演进目标，确认优化顺序和验收依据。
2. [代码结构](docs/05-代码结构.md) — 定位现有实现，沿调用链确认影响范围。
3. [Rust 后端开发](docs/06-后端开发.md) — 明确实现、重构和测试规范。
4. [Rust 模块协作说明](backend-rs/CLAUDE.md) — 确定修改位置、模块职责和具体验证方式。

涉及[前端](frontend/CLAUDE.md)或 [Python 支撑](backend/CLAUDE.md)时，再查对应模块指南。历史验收结论仅适用于当时验证的版本。
