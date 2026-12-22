# 12 - 章节生成质量与写入边界

候选结果、质量判断、正文写入和任务完成是不同的事实。排障时分别检查，尤其要区分章节质量提示与全书工作流的人工决策。

## 从质量输入到正文

| 环节 | 代码入口 | 审查重点 |
| --- | --- | --- |
| 生成输入 | [执行契约](../backend-rs/src/services/chapter_generation_execution_contract_service.rs)、[提示词](../backend-rs/src/services/chapter_generation_prompt_service.rs) | 项目默认值、请求覆盖、风格、目标字数、研究和修复上下文 |
| 候选执行 | [执行器](../backend-rs/src/services/chapter_candidate_executor_service.rs)、[排序](../backend-rs/src/services/chapter_candidate_rerank_service.rs) | 候选收集、排序与选择依据，空结果和失败原因 |
| 修复与收尾 | [字数修复](../backend-rs/src/services/chapter_candidate_word_budget_repair_service.rs)、[定向修复](../backend-rs/src/services/chapter_candidate_targeted_final_repair_service.rs)、[收尾](../backend-rs/src/services/chapter_candidate_finalize_service.rs) | 修复预算、质量信息和是否应用结果 |
| 推进批量任务 | [运行驱动](../backend-rs/src/services/chapter_batch_generation_runtime_state_service/runtime_driver_owner.rs) | 任务仍存在、正文实际落库、失败重试和检查点 |

## 批量生成的判断顺序

- `content_applied` 表示此次结果是否应用。模型输出完成或 SSE 结束都不能单独证明正文已写入。
- 未应用的候选命中 `quality_gate_action=retry` 时按现有重试策略处理当前章节。`manual_review` 在章节生成中用于记录质量信息，不能仅凭这个值把任务设为失败、阻塞恢复或要求人工处理。
- 写后检查发现任务或目标章节已移除时停止推进。应当写入的正文为空时走现有失败处理，防止把空章节当成成功。
- 全书自动创作另有运行、步骤和人工决策记录。不要把章节质量标记映射成全书审批操作。

## 重构验收

先覆盖正常候选、空正文、可重试结果、仅记录质量信息、取消与恢复并发、旧快照缺字段。核对正文、历史、任务状态、SSE 与界面显示。可以复用候选样本和状态构造，预期结果由各场景独立给出。

相关资料包括[章节入口](architecture/chapter-api-gateway-seams.zh-CN.md)、[生成回归](generation-modal-regression-checklist.md)和[架构路线](architecture/evolution.zh-CN.md)。
