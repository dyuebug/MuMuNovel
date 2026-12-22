# Python 支撑评估

对应[架构与优化路线第 6 阶段](evolution.zh-CN.md)。**保留全部 20 项，按行为逐项复核。** 其中 19 项位于 [test_support](../../backend/tests/test_support/) 的 `*_test_adapter.py`，另有一个独立的 `GrokSearchAdapter` 类。没有证据支持整批退役。最需要先处理的是批量任务复核与恢复条件的三种预期。

## 范围与共用依赖

- 扫描 `backend/` 与 `backend-rs/` 下 279 个受版本控制的 Python 文件，按文件后缀及以 `Adapter` 结尾的类声明取清单。排除编辑器、Trellis 脚本和历史归档。测试支撑目录共 116 个 Python 文件，其余辅助模块参与引用分析，未作为独立适配器计数。
- 所有行共用同一部署结论。两份 Compose、[镜像](../../backend-rs/Dockerfile)、[迁移执行器](../../backend-rs/src/services/schema_migration_metadata_service.rs) 均未直接执行这 20 项。回归测试经 [conftest.py](../../backend/tests/conftest.py) 加载 `migrator_app.models`，数据库样本使用 SQLite。部署探针与历史迁移另列于下文。
- 每行“保留依据”展示至少一个可独立失败的历史断言，Rust 列为实测的最接近用例。相同业务主题仅说明可以对照。框架内部对象身份、精确事件顺序和测试样本差异需单独判断。跳转锚点可能随代码移动，优先按函数名查找。

## 逐项评审

| 编号 | Python 适配器 | 保留依据及 Python 用例 | Rust 用例与剩余差异 |
| --- | --- | --- | --- |
| 01 | [background_tasks_route](../../backend/tests/test_support/background_tasks_route_test_adapter.py) | 相同用户、项目、任务类型和载荷指纹重复创建时复用活动任务 ID。 [T01 · reuse_existing_active_background_task_on_duplicate_create](../../backend/tests/test_api/test_background_tasks.py#L545) | [concurrent_identical_creations_share_one_task_and_queued_audit](../../backend-rs/src/api/background_tasks.rs#L2380) 同类去重。另测 Python 响应返回后才调度的顺序，见同文件 602 行。 |
| 02 | [batch_generation_orchestration](../../backend/tests/test_support/batch_generation_orchestration_test_adapter.py) | 3 章、每章 3000 字、开启分析时估时为 9。入队保留模型和检索词。 [T13 · calculate_estimated_time](../../backend/tests/test_services/test_batch_generation_owner_services.py#L134) | [should_build_batch_generation_create_response_payload](../../backend-rs/src/services/chapter_batch_generation_write_workflow_service.rs#L1426) 仅覆盖创建响应，估时公式和入队回调仍需同输入验证。 |
| 03 | [batch_generation_retry](../../backend/tests/test_support/batch_generation_retry_test_adapter.py) | 质量门通过后才写入候选，同步章节与项目字数，完成数为 1，生成历史仅一条。 [T05 · execute_batch_generation_should_apply_candidate_only_after_quality_gate_passes](../../backend/tests/test_api/test_chapters_batch_generation.py#L272) | [should_resolve_batch_generation_retry_boundaries](../../backend-rs/src/services/chapter_batch_generation_runtime_state_service/tests.rs#L1857) 仅覆盖重试边界，缺候选通过后跨表写入次数的整链对照。 |
| 04 | [batch_generation_route](../../backend/tests/test_support/batch_generation_route_test_adapter.py) | 创建两章后读回 pending、6.writing、空检查点和不可恢复标志。 [T06 · create_batch_generation_task_and_query_status](../../backend/tests/test_api/test_chapters_batch_status_resume.py#L28) | [should_keep_batch_generation_create_route_payload_contract](../../backend-rs/src/api/chapter_batch_generation.rs#L1229) 仅覆盖创建请求字段，缺创建后立即查询的完整响应对照。 |
| 05 | [batch_generation_run_wiring](../../backend/tests/test_support/batch_generation_run_wiring_test_adapter.py) | 默认执行器绑定写锁、等待、后续分析及事件发布函数。取消时刷新状态并抛出 CancelledError，见同目录 test_batch_generation_run_service.py 第 35 行。 [T15 · execute_batch_generation_in_order_with_default_wiring](../../backend/tests/test_services/test_batch_generation_run_wiring_service.py#L7) | [should_prepare_cancel_persistence_plan_from_runtime_owner](../../backend-rs/src/services/chapter_batch_generation_runtime_state_service/tests.rs#L3164) 验证取消持久化计划。Python 函数身份和异步取消异常无直接等价。 |
| 06 | [batch_generation_single_chapter_wiring](../../backend/tests/test_support/batch_generation_single_chapter_wiring_test_adapter.py) | 选中第 3 个候选时保留字数修复标志，分块包含指定章节号、ID 和正文。 [T17 · build_batch_generation_selected_candidate_progress_event_and_chunk_event](../../backend/tests/test_services/test_chapter_candidate_event_service.py#L49) | [should_build_selected_candidate_event_snapshot_from_generated_result_owner](../../backend-rs/src/services/chapter_batch_generation_runtime_state_service/tests.rs#L3798) 同类事件快照。缺依赖注入对象身份及相同分块样本对照。 |
| 07 | [batch_generation_status_read_owner](../../backend/tests/test_support/batch_generation_status_read_owner_test_adapter.py) | [T06 · manual_review_is_telemetry_and_failed_batch_can_resume](../../backend/tests/test_api/test_chapters_batch_status_resume.py) 检查质量标签与恢复请求 | [Rust 终态投影](../../backend-rs/src/services/chapter_batch_generation_task_payload_base_service.rs) 和 Python 共用两组样本。历史投影单独保留 |
| 08 | [chapter_analysis_route](../../backend/tests/test_support/chapter_analysis_route_test_adapter.py) | 缺少章节 ID 时返回空状态映射，手动触发另测任务创建。 [T04 · return_empty_batch_analysis_status_when_chapter_ids_missing](../../backend/tests/test_api/test_chapters_analysis.py#L21) | [should_build_batch_analysis_status_request_from_route_payload](../../backend-rs/src/api/chapter_analysis_routes.rs#L523) 仅覆盖批量分析请求转换，缺空输入的路由响应及手动触发链路对照。 |
| 09 | [chapter_annotation_route](../../backend/tests/test_support/chapter_annotation_route_test_adapter.py) | 注释路由传递章节 ID、请求、数据库会话，回包 ID 一致。 [T03 · delegate_annotation_route_to_compat_service](../../backend/tests/test_api/test_chapters.py#L2830) | [should_build_annotations_payload_from_story_memories_like_python_route](../../backend-rs/src/services/chapter_query_service/query_owner.rs#L1261) 验证从记忆构造标注。FastAPI 注入对象的身份无直接等价。 |
| 10 | [chapter_crud_route](../../backend/tests/test_support/chapter_crud_route_test_adapter.py) | 创建、更新后章节及项目字数均为 6，删除后查无章节，项目归零。 [T03 · handle_chapter_crud_and_project_word_count](../../backend/tests/test_api/test_chapters.py#L136) | [chapter_create_and_update_commit_project_word_delta_with_the_chapter](../../backend-rs/src/services/chapter_service/service_owner.rs#L648) 同类字数增量事务。还需对照整套 HTTP 增删改查及删除后回读。 |
| 11 | [chapter_expansion_plan_route](../../backend/tests/test_support/chapter_expansion_plan_route_test_adapter.py) | 同时更新摘要、关键事件和情绪，响应包含规划成功提示。 [T03 · update_chapter_expansion_plan](../../backend/tests/test_api/test_chapters.py#L500) | [chapter_writes_require_ownership_and_plan_updates_preserve_content](../../backend-rs/src/services/chapter_service/service_owner.rs#L685) 同类权限和计划写入，缺相同响应文案与嵌套字段逐项对照。 |
| 12 | [chapter_quality_route](../../backend/tests/test_support/chapter_quality_route_test_adapter.py) | 窗口移动后保留第 2、3 章，聚合数为 2，全量构建一次，至少增量更新一次。 [T08 · incrementally_slide_project_quality_trend_cache_when_window_moves](../../backend/tests/test_api/test_chapters_quality_views.py#L311) | [should_incrementally_slide_project_quality_trend_snapshot_when_window_moves](../../backend-rs/src/services/chapter_query_service/query_owner.rs#L1680) 同类滑窗复用。Python 额外检查调用次数和路由响应。 |
| 13 | [chapter_regeneration_route](../../backend/tests/test_support/chapter_regeneration_route_test_adapter.py) | 仅含流程元文本时抛出带明确原因的异常。 [T26 · sanitize_regeneration_content_and_raise_on_meta_text](../../backend/tests/test_services/test_chapter_regeneration_stream_service.py#L39) | [should_reject_meta_only_regeneration_result_as_empty](../../backend-rs/src/services/chapter_regeneration_stream_workflow_service.rs#L1270) 同类拒绝元文本，异常类型与提示文案仍需按 HTTP 错误对照。 |
| 14 | [outlines_route](../../backend/tests/test_support/outlines_route_test_adapter.py) | 验证前剔除内部用户字段，在生成请求中恢复用户身份，透传检索开关与查询。 [T10 · generate_outline_stream_should_strip_internal_user_id_before_validation](../../backend/tests/test_api/test_outlines.py#L111) | [new_outline_contract_applies_project_defaults_then_non_empty_request_overrides](../../backend-rs/src/api/outlines/contract_prepare_owner.rs#L628) 仅覆盖默认值及请求覆盖优先级，缺内部字段清理和检索转发对照。 |
| 15 | [single_generation_background_entry](../../backend/tests/test_support/single_generation_background_entry_test_adapter.py) | 显式传入依赖执行后台生成，项目缺失时返回 404 和 Project not found。 [T18 · raise_when_project_missing_during_background_generation_explicit_wiring](../../backend/tests/test_services/test_chapter_generation_background_route_wiring_entry.py#L104) | [single_generation_background_not_found_or_access_denied_remains_404](../../backend-rs/src/api/chapter_generation_routes.rs#L422) 同类 404 映射，缺后台依赖传递、文案和调用次数对照。 |
| 16 | [single_generation_background_orchestration](../../backend/tests/test_support/single_generation_background_orchestration_test_adapter.py) | 同一任务支持字符串和对象形式的章节 ID，刚创建的 UTC pending 任务不被误恢复。 [T33 · match_single_chapter_background_task_for_string_or_object_chapter_ids](../../backend/tests/test_services/test_single_chapter_background_generation_service.py#L22) | [should_match_single_generation_existing_background_task_for_string_or_object_chapter_ids](../../backend-rs/src/services/chapter_single_generation_existing_background_task_service.rs#L86) 匹配两种 ID 表示。UTC 时间边界需另行对照。 |
| 17 | [single_generation_stream_candidate](../../backend/tests/test_support/single_generation_stream_candidate_test_adapter.py) | 重试时保留候选和旧正文，允许临时草稿，不将内容应用到章节。 [T19 · build_selected_candidate_outcome_for_quality_gate_retry](../../backend/tests/test_services/test_chapter_generation_stream_candidate_service.py#L8) | [should_save_candidate_draft_when_quality_gate_plan_decision_requires_retry](../../backend-rs/src/services/chapter_generation_runtime_service.rs#L507) 同类重试草稿，缺完整旧正文、修复参数和草稿元数据对照。 |
| 18 | [single_generation_stream_entry](../../backend/tests/test_support/single_generation_stream_entry_test_adapter.py) | 准备请求时传入前章数据，章节缺失或先决条件不满足时中断。 [T20 · prepare_chapter_generation_stream_request](../../backend/tests/test_services/test_chapter_generation_stream_entry_service.py#L9) | [should_preserve_single_generation_stream_route_request_error_boundary](../../backend-rs/src/services/chapter_single_generation_stream_workflow_service.rs#L639) 仅覆盖流式请求错误边界，缺默认构造器与前章数据透传对照。 |
| 19 | [single_generation_stream_orchestration](../../backend/tests/test_support/single_generation_stream_orchestration_test_adapter.py) | 依次发送完成、质量指标、结果、分析已启动和结束信号，同文件另测人工复核提示。 [T22 · emit_chapter_generation_stream_plan_in_order](../../backend/tests/test_services/test_chapter_generation_stream_finalize_service.py#L78) | [should_project_single_generation_stream_success_event_order_from_analysis_owner](../../backend-rs/src/services/chapter_single_generation_stream_workflow_service.rs#L834) 同类中间事件顺序，首尾事件和人工复核提示未逐项等价。 |
| 20 | [GrokSearchAdapter](../../backend/tests/test_support/chapter_web_research_test_support.py#L346) | 解析 SSE 分块与合并 JSON，根地址默认补 /v1，空地址报错。 [T29 · parse_streaming_response_from_sse_chunks](../../backend/tests/test_services/test_grok_search_adapter.py#L31) | [should_build_grok_assets_from_structured_response](../../backend-rs/src/services/chapter_single_generation_prepare_service/research_payload_owner.rs#L2156) 仅覆盖结构化检索资产，缺同一组 URL、分块和合并 JSON 的传输层验证。 |

## 调用关系

编号对应上表。直接引用包含静态导入、局部导入、动态导入和 `sys.modules` 重绑定。间接入口按引用关系递归反查，去掉已列在直接引用里的测试模块。它表示改动可能影响的测试收集范围，不能据此推断每条用例都执行了相关分支。

- **H** 为 [chapters_test_support.py](../../backend/tests/test_api/chapters_test_support.py#L97)，处理章节测试路由、替身重绑定与延迟导入。**W** 为 [wizard_generation_test_support.py](../../backend/tests/test_support/wizard_generation_test_support.py)。
- 06 在 [test_app_factory.py](../../backend/tests/test_api/test_app_factory.py#L37) 还出现在旧模块导入限制名单，仅为字符串。20 的类由 [ChapterWebResearchService](../../backend/tests/test_support/chapter_web_research_test_support.py#L809) 实例化，类级直接测试为 [test_grok_search_adapter.py](../../backend/tests/test_services/test_grok_search_adapter.py)。表中 20 的其余条目追踪同文件模块。
- 02、04、07 的路径写入 Rust [恢复契约](../../backend-rs/src/services/chapter_batch_generation_read_context_service/task_recovery_owner.rs#L70) 与[任务视图契约](../../backend-rs/src/services/chapter_batch_generation_task_payload_base_service/task_view_payload_owner.rs#L502)，03 的路径写入[生成历史契约](../../backend-rs/src/services/chapter_generation_history_persistence_service/persistence_owner.rs#L75)。移动前同步核对元数据、终态和各自的契约测试。路径字符串不执行 Python。

| 编号 | 直接引用方 | 间接测试入口 |
| --- | --- | --- |
| 01 | T01 | 无 |
| 02 | 04、16、T13 | T03、T04、T05、T06、T07、T08、T09、T18、T33 |
| 03 | 05、17、H、T05、T07 | T03、T04、T06、T08、T09、T13、T14、T15、T18、T19、T20、T21、T22、T23、T24、T33 |
| 04 | H | T03、T04、T05、T06、T07、T08、T09 |
| 05 | 02、15、16、H、T03、T05、T06、T14、T15 | T04、T07、T08、T09、T13、T18、T33 |
| 06 | 05、18、19、H、T02、T03、T05、T07、T13、T16、T17 | T04、T06、T08、T09、T14、T15、T18、T20、T21、T22、T23、T24、T33 |
| 07 | 04、15 | T03、T04、T05、T06、T07、T08、T09、T18 |
| 08 | H、T03 | T04、T05、T06、T07、T08、T09 |
| 09 | H、T03 | T04、T05、T06、T07、T08、T09 |
| 10 | H、T03 | T04、T05、T06、T07、T08、T09 |
| 11 | H、T03 | T04、T05、T06、T07、T08、T09 |
| 12 | H | T03、T04、T05、T06、T07、T08、T09 |
| 13 | H、T03、T09、T25、T26、T27 | T04、T05、T06、T07、T08 |
| 14 | 01、18、T10、T11、T12、T30、T31、T32 | T01、T03、T04、T05、T06、T07、T08、T09、T20、T24 |
| 15 | H、T18 | T03、T04、T05、T06、T07、T08、T09 |
| 16 | 15、T33 | T03、T04、T05、T06、T07、T08、T09、T18 |
| 17 | 18、19、T19 | T03、T04、T05、T06、T07、T08、T09、T20、T21、T22、T23、T24 |
| 18 | H、T03、T07、T20、T24 | T04、T05、T06、T08、T09 |
| 19 | 18、T21、T22、T23 | T03、T04、T05、T06、T07、T08、T09、T20、T24 |
| 20 | 06、13、14、T07、T28、T29、W | T01、T02、T03、T04、T05、T06、T08、T09、T10、T11、T12、T13、T14、T15、T16、T17、T18、T20、T21、T22、T23、T24、T25、T26、T27、T30、T31、T32、T33 |

### 测试入口索引

| 编号 | 测试模块 | 编号 | 测试模块 |
| --- | --- | --- | --- |
| T01 | [test_api/test_background_tasks.py](../../backend/tests/test_api/test_background_tasks.py) | T18 | [test_services/test_chapter_generation_background_route_wiring_entry.py](../../backend/tests/test_services/test_chapter_generation_background_route_wiring_entry.py) |
| T02 | [test_api/test_chapter_quality_metrics.py](../../backend/tests/test_api/test_chapter_quality_metrics.py) | T19 | [test_services/test_chapter_generation_stream_candidate_service.py](../../backend/tests/test_services/test_chapter_generation_stream_candidate_service.py) |
| T03 | [test_api/test_chapters.py](../../backend/tests/test_api/test_chapters.py) | T20 | [test_services/test_chapter_generation_stream_entry_service.py](../../backend/tests/test_services/test_chapter_generation_stream_entry_service.py) |
| T04 | [test_api/test_chapters_analysis.py](../../backend/tests/test_api/test_chapters_analysis.py) | T21 | [test_services/test_chapter_generation_stream_execution_service.py](../../backend/tests/test_services/test_chapter_generation_stream_execution_service.py) |
| T05 | [test_api/test_chapters_batch_generation.py](../../backend/tests/test_api/test_chapters_batch_generation.py) | T22 | [test_services/test_chapter_generation_stream_finalize_service.py](../../backend/tests/test_services/test_chapter_generation_stream_finalize_service.py) |
| T06 | [test_api/test_chapters_batch_status_resume.py](../../backend/tests/test_api/test_chapters_batch_status_resume.py) | T23 | [test_services/test_chapter_generation_stream_orchestration_service.py](../../backend/tests/test_services/test_chapter_generation_stream_orchestration_service.py) |
| T07 | [test_api/test_chapters_candidate_rerank.py](../../backend/tests/test_api/test_chapters_candidate_rerank.py) | T24 | [test_services/test_chapter_generation_stream_wiring_service.py](../../backend/tests/test_services/test_chapter_generation_stream_wiring_service.py) |
| T08 | [test_api/test_chapters_quality_views.py](../../backend/tests/test_api/test_chapters_quality_views.py) | T25 | [test_services/test_chapter_regeneration_context_service.py](../../backend/tests/test_services/test_chapter_regeneration_context_service.py) |
| T09 | [test_api/test_chapters_stream_routes.py](../../backend/tests/test_api/test_chapters_stream_routes.py) | T26 | [test_services/test_chapter_regeneration_stream_service.py](../../backend/tests/test_services/test_chapter_regeneration_stream_service.py) |
| T10 | [test_api/test_outlines.py](../../backend/tests/test_api/test_outlines.py) | T27 | [test_services/test_chapter_regenerator.py](../../backend/tests/test_services/test_chapter_regenerator.py) |
| T11 | [test_api/test_wizard_stream.py](../../backend/tests/test_api/test_wizard_stream.py) | T28 | [test_services/test_chapter_web_research_service.py](../../backend/tests/test_services/test_chapter_web_research_service.py) |
| T12 | [test_services/test_auto_postprocess_services.py](../../backend/tests/test_services/test_auto_postprocess_services.py) | T29 | [test_services/test_grok_search_adapter.py](../../backend/tests/test_services/test_grok_search_adapter.py) |
| T13 | [test_services/test_batch_generation_owner_services.py](../../backend/tests/test_services/test_batch_generation_owner_services.py) | T30 | [test_services/test_outline_guidance_alignment.py](../../backend/tests/test_services/test_outline_guidance_alignment.py) |
| T14 | [test_services/test_batch_generation_run_service.py](../../backend/tests/test_services/test_batch_generation_run_service.py) | T31 | [test_services/test_prompt_creative_mode.py](../../backend/tests/test_services/test_prompt_creative_mode.py) |
| T15 | [test_services/test_batch_generation_run_wiring_service.py](../../backend/tests/test_services/test_batch_generation_run_wiring_service.py) | T32 | [test_services/test_prompt_structure_blueprint.py](../../backend/tests/test_services/test_prompt_structure_blueprint.py) |
| T16 | [test_services/test_batch_generation_single_chapter_wiring_service.py](../../backend/tests/test_services/test_batch_generation_single_chapter_wiring_service.py) | T33 | [test_services/test_single_chapter_background_generation_service.py](../../backend/tests/test_services/test_single_chapter_background_generation_service.py) |
| T17 | [test_services/test_chapter_candidate_event_service.py](../../backend/tests/test_services/test_chapter_candidate_event_service.py) |  |  |

## 失败任务的终态对照

Rust、Python 默认读模型和运维探针采用[同一组样本](../../backend/tests/test_tools/batch_terminal_cases.json)检查失败任务。无论是否带 `manual_review` 标签，任务的 `terminal_reason` 为 `error`，`terminal_label` 为“执行失败”，`review_required` 为 false，`can_resume` 为 true。失败章节保留质量诊断。实际恢复仍需通过用户归属、任务状态和章节检查点校验。

历史 Python 读模型曾要求复核并禁止恢复，旧探针曾同时要求复核和允许恢复。现仅[兼容回归](../../backend/tests/test_tools/test_batch_terminal_alignment.py)显式调用 `build_legacy_batch_task_terminal_status` 检查旧行为。探针响应校验和历史 API 恢复请求已在测试中覆盖。线上探针需要独立运行并记录环境。

## 迁移、部署和运维

下表覆盖 `backend/tools` 的 12 个脚本、数据库初始化工具和 `backend-rs/tools` 的 3 个脚本。未找到自动调用方的 CLI 仍可能被外部运维使用。全部保留，失效入口单独标记。

| 范围 | 调用方、输入和保留原因 |
| --- | --- |
| [历史迁移](../../backend/alembic/postgres/) 与 [migrator_app](../../backend/migrator_app/) | 28 个修订和 env.py 维护历史 PostgreSQL 图，25 个迁移应用文件提供模型等支持。工具测试核对模型注册、人工决策迁移和项目字数回填与 Rust 修订及 SQL 的一致性。严禁以 Rust 新库初始化成功代替旧库升级验证。 |
| [alembic_versioning.py](../../backend/tools/alembic_versioning.py) 与 [check_alembic_revision_health.py](../../backend/tools/check_alembic_revision_health.py) | 前者供 Alembic env 和健康检查使用，处理版本列容量等差异。后者由 [专项 CI](../../.github/workflows/alembic-revision-health.yml) 和 [PowerShell 入口](../../check-alembic-health.ps1) 调用，检查修订图。 |
| [setup_postgres.py](../../backend/scripts/setup_postgres.py) | 独立初始化工具可创建用户、数据库、授权并更新环境文件，建表调用 Rust migration-executor。工具测试替换子进程核对命令。Compose 直接挂载 [init_postgres.sql](../../backend/scripts/init_postgres.sql) 并运行 Rust 迁移服务。 |
| [run_strangler_gateway_smoke.py](../../backend/tools/run_strangler_gateway_smoke.py) | [部署](../../deploy-strangler.ps1#L55) 和[快速部署](../../redeploy-fast.ps1#L52) 调用，读取[探针清单](../../deploy/strangler-gateway-probes.json)。测试覆盖路由组、登录要求、字段提取和探针选择。Rust 单元测试无法替代经 Nginx 的检查。 |
| [run_novel_autopilot_smoke.py](../../backend/tools/run_novel_autopilot_smoke.py) | 导入上述网关工具，验证自动创作步骤、任务完成和人工操作。工具回归覆盖脚本逻辑。真实调用会写入业务数据，需独立测试环境。 |
| [run_batch_terminal_status_smoke.py](../../backend/tools/run_batch_terminal_status_smoke.py) | 通过 Docker 与 psql 写入、清理样本并调用 HTTP 核对终态，按共用样本核对失败终态和章节诊断。 |
| [run_settings_probe_smoke.py](../../backend/tools/run_settings_probe_smoke.py) 与 [run_live_regression_retest.py](../../backend/tools/run_live_regression_retest.py) | 独立 CLI 分别走登录后设置探测、实时业务 HTTP 与 SSE 回归，依赖运行中的服务和隔离账号。未执行联网检查。 |
| [perf_evidence_runner.py](../../backend/tools/perf_evidence_runner.py) 与 [perf_http_bench.py](../../backend/tools/perf_http_bench.py) | 前者调用后者运行多场景请求并保存性能报告。依赖目标服务，需复核地址、并发和写入范围。 |
| [check_text_encoding_health.py](../../backend/tools/check_text_encoding_health.py) 与 [run_runtime_artifact_cleanup.py](../../backend/tools/run_runtime_artifact_cleanup.py) | 前者读取源码检查编码，有工具单测。后者归档、移动及清理运行文件，单独评审保留周期和目录，未执行清理。 |
| [generate_v3_fusion_acceptance_report.py](../../backend/tools/generate_v3_fusion_acceptance_report.py#L28) | 历史报告脚本读取提示词同步规则并列出 test_chapters.py 等测试，间接涉及 H。引用的 backend/app/services/prompt_service.py 与 backend/tests/test_api/test_inspiration.py 已缺失。保留历史记录，其结果不能作为现行验收凭据。 |
| [build_metrics.py](../../backend-rs/tools/build_metrics.py) | [构建指南](../../backend-rs/BUILDING.md#L61) 的手工测量入口，记录工具链、锁文件、耗时和采样结果。 |
| [mcp_stdio_fixture.py](../../backend-rs/tools/mcp_stdio_fixture.py) 与 [provider_tls_fixture.py](../../backend-rs/tools/provider_tls_fixture.py) | 分别由 Rust [MCP 测试](../../backend-rs/src/mcp/client/tests.rs#L80) 和 [OpenAI 传输测试](../../backend-rs/src/ai/clients/openai/transport_tests.rs#L305) 引用。相关测试依赖可用的 Python 子进程，不能据生产镜像判断可删。 |

## 验证记录和回退

[后端 CI](../../.github/workflows/backend-ci.yml#L92) 使用 Python 3.11，仅运行 tests/test_tools。此次本地验证使用 Windows Python 3.12.10、pytest 8.3.4，复制受控源码及探针清单到独立临时目录，数据库 URL 指向内存 SQLite，模型库离线。完整历史回归另依赖 FastAPI、aiosqlite、模型库等，CI 的两份依赖列表并未覆盖全部。

| 位置 | 检查 | 结果 |
| --- | --- | --- |
| backend | `python -m pytest -p no:cacheprovider tests/test_tools` | 77 通过 |
| backend | `python -m pytest -p no:cacheprovider tests/test_api tests/test_services` | 823 通过 |
| backend | `python tools/check_alembic_revision_health.py` | 历史单头 `20260810_project_current_words_backfill`，后续追加 `20261221_shared_tasks` |
| Rust | 使用本机已有测试可执行文件，按上表函数名从 `--list` 解析完整名称并用 `--exact` 运行 | 20 通过，0 忽略。随后重新编译并运行工作区测试，按表中函数名核对 20 项均通过。未验证线上服务 |

复查时从仓库根目录运行 `git ls-files 'backend/*.py' 'backend-rs/*.py'`，核对文件名和类声明。解析 Python import、from import、延迟加载字符串并搜索 Rust、工作流与部署脚本中的路径。Rust 用例可用 `cargo test --locked --manifest-path backend-rs/Cargo.toml <函数名>` 逐项复测，确认实际命中数。动态拼接和仓库外调用无法靠静态引用完全排除。

本阶段只做评估。后续若迁移某项，先固定同一输入下的字段、错误和副作用，再逐个迁移直接引用、H 的动态绑定、相关探针与路径契约。保留原测试入口直到各调用方验证通过。回归失败时恢复原绑定与探针，沿用既有迁移历史，不回写旧修订。
