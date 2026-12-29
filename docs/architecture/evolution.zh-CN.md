# MuMuNovel 架构与优化路线

本文记录工作区的架构基线和后续改进顺序。**现状**以代码和部署配置为准。**目标**用于评审下一次变更，不代表已经上线或授权删除兼容能力。操作步骤见[部署指南](../09-部署指南.md)，源文件导航见[代码结构](../05-代码结构.md)。

## 当前系统

```text
React 浏览器端
  └─ HTTP / SSE → 宿主机 8005 → Nginx 80 → Rust / Axum 8001
                                          ├─ 服务与工作流 → PostgreSQL
                                          │              → AI 供应商、MCP
                                          ├─ 通用任务注册表 → 本地快照或 PostgreSQL 租约
                                          └─ 静态资源和 SPA 回退

启动依赖  PostgreSQL 健康 → Rust db-migrator 成功退出 → Rust 后端 /readyz 就绪 → Nginx
```

生产部署由 [Compose](../../docker-compose.strangler.yml) 编排。后端和迁移程序共用 Rust 镜像，前端单独构建。Python 保存历史迁移映射、测试适配器和运维工具。当前仍有 SQL 初始化脚本和前端产物放在 `backend/` 下。详见 [Python 支撑边界](../../backend/CLAUDE.md)。

### 当前代码边界

[页面与业务模块对照](../05-代码结构.md#从页面追踪到业务模块)给出完整入口。React 将单页专用 UI、交互与小型辅助函数放在页面目录，跨页面工作流、请求和状态保留独立边界。Rust 在 `api` 与 `services` 层内按业务分组。模块目录控制代码可见性，Cargo 工作区与部署单元维持原有划分。

## 目标与取舍

继续在一个 Rust 进程内按业务划分模块。先用现有目录、私有子模块和小范围可见性约束依赖。只有独立的稳定契约值得单独形成 crate，例如 [generation-contract](../../backend-rs/crates/generation-contract/src/lib.rs)。暂不要求引入微服务、消息队列、通用仓储接口或整仓迁移目录。

| 业务边界 | 应由谁决定 | 应留在边界外 |
| --- | --- | --- |
| 项目与章节 | 所有权校验、章节修改、历史记录和业务一致性 | HTTP 状态码、前端提示 |
| 生成与大纲 | 生成参数、候选选择、重试条件和质量规则 | 供应商原始响应格式、连接细节 |
| 批量生成 | 创建、取消、恢复、检查点和终态条件 | SSE 连接生命周期、弹窗是否展开 |
| 全书自动创作 | 运行与步骤推进、人工决策、预算和过期执行拒绝 | 页面轮询周期、数据库驱动错误文案 |
| 前端功能模块 | 用户交互、请求归属、展示与过期响应丢弃 | 后端最终状态裁决 |

请求经过 HTTP 适配、用例编排和业务判断。用例协调数据读写和外部调用，纯业务规则只接收必要数据，不依赖 Axum、SeaORM 或供应商 SDK。简单查询沿用现有服务。出现事务复用或复杂查询时，再在业务模块内封装持久化。保留现有 HTTP 字段、SSE 事件、历史快照和错误语义。

## 生成业务的控制流与数据流

```text
控制流  页面操作 → 单章或批量客户端 → HTTP 路由 → 用例校验 → 任务事务 → 执行器
数据流  请求参数 → 业务输入 → 上下文和生成配置 → 模型输出 → 业务结果 → 正文、历史、快照
展示    业务事件 → SSE 编码 → 页面
        已提交任务和快照 → 状态查询 → 前端状态映射 → 任务中心和页面
```

单章和批量各自创建任务，共用[查询、取消、恢复接口](../../frontend/src/services/modules/chapterTaskOperations.ts)。[跟踪客户端](../../frontend/src/features/chapters/trackedChapterTask.ts)校验读取结果的任务 ID 和请求归属，再映射进度、检查点和人工复核信息。单章优先使用当前章节 ID，批量保留服务端检查点。路由将请求转换为用例输入，保留各入口的字段默认值、校验顺序及错误映射。

[章节状态](../../backend-rs/src/services/chapters/task_status.rs)统一控制活动查询和命令条件。仅 pending、running 可取消，仅 failed、cancelled 可申请恢复，未知历史值保留读取能力。恢复还要核对原终态和完成时间。单章后台执行从 pending 领取，写入前锁定任务并核对用户、章节、running 和数据库回读的启动时间。批量还校验进度和重试轮次。[正文写入事务](../../backend-rs/src/services/chapters/generation/history_persistence/persistence_owner.rs)协调章节、历史和项目字数。单章完成或失败与相应快照在后续同一事务提交。取消会阻止后续执行写入，已提交的正文仍保留。

[后台单章正文凭据](../../backend-rs/src/services/chapters/single_generation/runtime_state/chapter_commit.rs)随正式正文或临时草稿、历史和字数一起提交。`single_chapter_commit_v1` 保存历史 ID、未裁剪正文摘要和质量门信息，不复制正文。生成或恢复返回的内部结果携带这份凭据，供后续分析和终态写入时与库内快照比对。该凭据不进入对外检查点。

取消或超时后申请恢复时，排队前和领取后均校验任务、章节、项目、历史、正文和更新时间。已提交的正文跳过生成模型配置、调研和生成。已关联的分析只认原记录及其正文摘要，尚未关联时沿用原分析开关和可选分析语义。凭据损坏或领取时发生变化会停止执行。仅候选、直接生成和无凭据的历史快照沿用原路径。

[单章终态提交](../../backend-rs/src/services/chapters/single_generation/runtime_state/lifecycle_owner.rs)在模型等待结束后开启事务。旧轮次或已取消的执行者不能写入成功或失败。当前轮次消费正文凭据前，复核项目归属、章节版本与原文、历史、质量门和已关联分析。冲突时写入失败终态，保留现有凭据和用户编辑。数据库写入失败时任务与检查点一起回滚。只有校验通过的完成或质量门重试才清空凭据，保留质量失败后主动重试的能力。

[业务事件](../../backend-rs/src/utils/generation.rs)由 [SSE 适配器](../../backend-rs/src/utils/sse.rs)编码。批量订阅断开即停止该连接的查询和心跳，后台任务继续。单章直接生成和整章重写保留已启动的写入流程，局部重写预览断开时停止等待模型输出。用户需要终止后台任务时应调用取消接口。

[模型调用](../../backend-rs/src/services/generation/client.rs)封装配置、文本生成和 JSON 解析。[角色与组织](../../backend-rs/src/services/cast/cast_generation.rs)共用项目上下文和提示词渲染。向导世界观、职业、角色、大纲、基础设定与大纲展开共用[流收集](../../backend-rs/src/services/generation/stream.rs)，分离推理和正文，按正文字符更新进度。各用例决定部分输出是否可用、重试、审计与保存。[灵感服务](../../backend-rs/src/services/story/inspiration.rs)供 HTTP 和后台任务调用，流结束前任何错误都会使本次输出失效。研究结果以实际状态和素材为准。自动创作复用生成能力，继续独立管理运行版本、步骤、预算和人工决策。

### 正文提交与版本边界

| 写入入口 | 提交前必须满足的条件 |
| --- | --- |
| [手动编辑](../../backend-rs/src/services/chapters/crud/service_owner.rs)和整章重生成对比 | 新客户端将原始正文和版本一起保留。确认时传入原版本，服务端在行锁内比较版本。冲突保留待采纳内容，不能重新取最新版本后静默重试 |
| [候选、自动修订草稿](../../backend-rs/src/services/chapters/draft/apply.rs) | 两种来源分别校验文本和准备历史，共用提交事务。允许旧草稿仅放宽草稿创建时间判断。条件更新始终匹配本次请求的章节快照，再写字数差和历史。相同快照的第二次写入发生冲突 |
| [单章和批量生成](../../backend-rs/src/services/chapters/generation/history_persistence/persistence_owner.rs) | 后台执行者先在事务内复核执行权。只保留候选时同样校验章节快照，单章和批次正文与各自凭据原子写入 |
| [全书创作](../../backend-rs/src/services/novel_autopilot/chapter_repository.rs) | 保留独立的运行版本、执行轮次、步骤和章节业务快照检查，复用正文、项目字数、历史写入 |

批量生成在正文提交和分析之间保留[正文凭据](../../backend-rs/src/services/chapters/batch_generation/runtime_state/chapter_commit.rs)。生成前用同一次快照读取决定复用正文或准备生成输入。新凭据在原事务内记录任务 ID 和生成历史 ID，这两个字段不进入对外检查点。恢复预检、领取后复用、分析和清除凭据时，按 ID 核对任务、章节、历史类型、采纳标记和正文。历史创建时间与章节更新时间取自同一次提交，回读值必须一致。即使正文相同，章节版本变更也会阻断旧结果。两个 ID 均缺失的旧凭据沿用摘要校验，缺少其中一个或历史记录损坏时停止推进。

批量正文提交、分析进度、章节成功和质量重试在事务中先锁任务。提交正文或核验已有正文凭据时，再锁定章节并复核项目归属。成功和质量重试在事务内核对当前章节，即使没有正文凭据也不能切换到其他章节。快照仍处于 `analysis_started` 或 `analysis_retry` 时，迟到的收尾停止，不推进生成次数或写入失败。清除凭据前还要确认已关联的分析仍存在、来源匹配且已发布。关闭分析或分析前的质量重试允许没有关联。发生业务冲突时保留凭据，当前轮次尝试写入失败，旧轮次不能覆盖后续执行者。保护截至清除凭据的事务提交，之后的正常编辑不追溯已完成章节。

[单章和批量入队](../../backend-rs/src/services/chapters/batch_generation/runtime_state/runtime_snapshot_owner.rs)在创建和每次恢复时生成新的 `generation_dispatch_id`，随任务和运行快照一起提交。执行器使用该次提交返回的任务 ID 和派发标识。领取时先锁定任务，再校验用户、pending 状态和快照中的派发标识，单章还校验章节 ID。即使取消后用完全相同的输入重新排队，旧派发也不能领取。单章和批量共用[对外检查点投影](../../backend-rs/src/services/chapters/batch_generation/task_payload_base/metadata_owner.rs)，响应不包含该内部标识。

[批量恢复](../../backend-rs/src/services/chapters/batch_generation/resume_task_command/resume_launch_owner.rs)按原任务章节顺序定位。若同时存在最后完成章和待分析正文，待分析章必须紧随最后完成章。恢复排队在任务锁内复核预检时的正文凭据和最后完成章，发生变化时回滚重置。领取时再次比对批量凭据和位置，拒绝时保留等待中的任务和快照。派发对象只在进程内携带这些值，不向外增加字段。

领取后，首个恢复章节在构建模型输入前用同一份快照比对待分析正文凭据。凭据消失或被替换时按正文冲突处理。普通错误重试继续核对原凭据，质量门成功提交重新生成请求后解除本次约束。

[批量执行器](../../backend-rs/src/services/chapters/batch_generation/runtime_state/runtime_driver_owner.rs)在领取事务中写入运行状态和准备检查点。仅领取成功的执行者在释放任务写锁前注册本进程的取消令牌，提交后才开始逐章执行。重复派发不能替换正在运行的令牌。不同进程不共享令牌。

[后台单章和批量生成](../../backend-rs/src/services/chapters/generation/mod.rs)在调用正文或后续分析模型前，按任务、用户、运行状态、当前章节查询启动时间，批量还匹配完成数和生成重试次数。启动前读取失败时不发起请求。等待期间每隔 2 秒复查一次，确认取消、记录消失或轮次变化后结束本地等待。复查失败时保留正在等待的请求，稍后再查。实际发现时间还受数据库响应和调度影响。复查与模型调用一起结束，不写心跳，不替代事务内校验。直接调用不查询后台任务。停止等待无法撤销供应商已经收到的请求或保证不计费。

章节准备重试在退避结束后核对已提交的重试次数。单次执行依次检查前置章节、生成结果、质量门、正文写入和分析结果，外层循环统一决定重试或退出。[普通生成与质量修复](../../backend-rs/src/services/chapters/batch_generation/runtime_state/retry_routing_owner.rs)共用生成重试上限，计数无法再递增时停止重试。分析仍有独立的三次尝试预算。

批量重试提交检查点后，超过 2 秒的退避复用模型等待的执行权复查。普通生成和质量修复核对已递增的生成重试次数，分析退避仍核对原生成轮次。即使本地未收到取消通知，确认其他进程已取消或接管后也会提前退出。短退避不额外查询，后续步骤仍须校验执行权。

正文提交、候选事件和分析进度共用 [ChapterAttempt](../../backend-rs/src/services/chapters/batch_generation/runtime_state/chapter_commit.rs) 的任务行锁校验，核对运行状态、用户、启动时间、当前章节、完成数和生成重试次数。[章节状态迁移](../../backend-rs/src/services/chapters/batch_generation/runtime_state/runtime_persistence_owner.rs)在锁内复核进度和预期生成轮次。成功只能确认当前章节一次，并清零生成重试次数。分析失败记录的分析次数与写入前核对的生成重试次数分开处理。

[分析检查点](../../backend-rs/src/services/chapters/batch_generation/runtime_state/follow_up_analysis_owner.rs)使用本次分析返回的已保存记录，避免同章并发分析串用评分。[质量摘要与最新指标](../../backend-rs/src/services/chapters/batch_generation/runtime_state/quality_payload_owner.rs)共用最弱项、修复建议和质量门判断。质量结果和分析完成事件一次提交。分析启动或重试检查点写入失败时停止推进。分析失败诊断随任务失败一同提交，下一章修复提示随本章成功一同提交。

批次在当前生成尝试的任务行锁内创建分析任务，与 `analysis_started` 检查点一起提交。分析任务准备失败时，先回滚，再重新校验执行权并写入无任务 ID 的启动检查点，沿用直接分析路径。两条路径都在提交后才调用模型。正文写入、分析结果与批次终态仍分阶段提交，进程退出后不能据此推断模型是否已执行或计费。

[普通生成失败](../../backend-rs/src/services/chapters/batch_generation/runtime_state/retry_routing_owner.rs)无论进入退避还是耗尽预算，都在任务锁内复核章节位置。加载下一章失败时核对加载前的位置，启动章节后则核对目标章。进入分析启动、退避或完成阶段后，迟到的章节启动、候选进度、正文写入和普通失败都不能覆盖分析事件。质量重试和章节成功仍须独立核验正文及关联分析。

同一生成轮次内，[分析重试](../../backend-rs/src/services/chapters/batch_generation/runtime_state/follow_up_analysis_owner.rs)只从本章的 `analysis_retry` 检查点领取指定次数，重复启动不能替换已启动的子任务。分析结果落库、即时发布、重试和写入失败终态时，都先锁定批次，核对 `analysis_started`、章节、分析子任务 ID 和发起调用时的分析次数。仅保留候选、没有正文凭据时也要核对。正文凭据已关联分析时，即使尚未发布评分，也拒绝迟到的失败。有正文凭据时，当前回调还要复核凭据、版本和项目归属。失败终态和诊断同事务写入，正文冲突保留原凭据。退避等待在提交后进行。

分析失败时，任务的 `current_retry_count` 和 `failed_chapters[].retry_count` 保留生成重试次数。分析诊断和错误消息使用 `analysis_retry_count`，首次尝试为 0，第三次尝试为 2。兼容字段 `analysis_max_retries` 仍表示尝试总上限 3。旧任务的历史诊断不回填。

[分析任务状态迁移](../../backend-rs/src/services/chapters/analysis/analyze/analysis_owner.rs)按任务、用户、项目、章节和允许的前态共同更新。[分析落库](../../backend-rs/src/services/chapters/analysis/runtime/persistence_owner.rs)在事务内复核章节所属项目、当前正文和项目所有者。后台单章和批量分析先锁定本轮生成任务。单章已写入正文时，构造分析输入前还要确认库内正文与未裁剪的生成原文相同，避免把旧分析写到用户刚编辑的章节。单章和携带历史 ID 的批量任务共用[历史校验](../../backend-rs/src/services/chapters/generation/history_persistence/persistence_owner.rs)。评分按凭据中的历史 ID 写入，与分析记录、衍生数据和分析 ID 关联一起提交。即使存在更新的同文历史，也不会给它写入本次评分。仅保留候选时仍可使用独立分析输入。单章后续分析沿用可选语义，分析失败不会撤销已提交正文。直接分析回退要求启动检查点显式记录 `analysis_task_id: null`，由分析次数区分同章不同轮次。

批量任务有正文凭据时，分析记录、衍生数据、分析任务完成状态和 `batch_chapter_commit_v1.analysis` 关联一起提交。即时回调先核对返回的分析，发布和恢复都在事务内按关联 ID 加锁回读原分析，复核项目、章节、正文摘要和分析重试次数。尚未发布的评分随完成事件和发布标记一起提交，已发布的结果直接沿用快照，避免重复追加质量历史。关联损坏或记录缺失时停止推进。无关联的历史凭据仍走原分析流程，结果事务提交前的中断仍可能导致模型重复调用。

[恢复准备](../../backend-rs/src/services/chapters/batch_generation/resume_task_command/resume_launch_owner.rs)在重新排队前检查已有分析关联。记录缺失、归属或正文摘要不符、分析轮次或发布标记无效时，保留原任务和快照，返回已有的检查点错误。数据库读取失败按内部错误处理。执行器取得任务行锁后再次校验，防止预检后的数据变化被忽略。

[取消批次](../../backend-rs/src/services/chapters/batch_generation/runtime_state/startup_and_command_projection_owner.rs)在同一事务内按任务和用户读取并锁定记录，再按任务、用户、项目和活动状态更新。已运行的任务还要匹配原启动时间。若执行器先领取，取消命令可在锁定后取消该执行者。客户端只传任务 ID，因此首次读取前已经完成的重新排队无法与当前轮次区分。取得写入权后按当前完成数构造取消检查点，只合并取消字段，保留已提交的正文凭据、分析关联和质量历史。响应使用该事务保存的快照。事务提交前取得本进程当前执行器的令牌，成功提交后仅通知该令牌，避免误停刚恢复的新执行器。

草稿快照保护覆盖一次读取到提交之间的竞争。用户刷新后主动再次强制应用会产生新的请求快照，不能用草稿 ID 当作永久去重键。导入新章节、单段润色的生成历史和正式章节更新也有不同的写入含义。

[候选选择](../../backend-rs/src/services/chapters/candidate/rerank.rs)和定向修复种子按原排序键单次遍历取最优，完全同分保留首项。任何改变分值精度、门槛、索引优先级或回退顺序的变更都需要单独评审。

单章回退和批量修复共用[近期质量查询](../../backend-rs/src/services/chapters/quality_metrics_query/query_owner.rs)。查询同项目目标章之前最近 3 章的 ID，每章按原创建时间倒序读取最多 30 条生成记录的结果字段，从中保留最近 20 条有效指标，按时间正序计算章内摘要。缺少指标不会向更早章节或记录补取。两条入口保留各自的汇总范围和提示词语义。

### 模型传输与编辑器回填

[模型 SSE 读取器](../../backend-rs/src/ai/clients/sse.rs)按字节缓存数据，完整行到达后才解码 UTF-8。OpenAI、Anthropic、Gemini 各自解析业务字段。HTTP 200 之后的错误帧仍是失败，OpenAI 实时和缓冲响应共用错误判断与工具参数拼接。[模型服务](../../backend-rs/src/ai/service.rs)仅在主模型首包报告可回退错误时切换模型。调用方释放接收端后，转发任务停止等待首包、后续分片或备用模型，底层请求随接收端释放。

[HTTP 客户端](../../frontend/src/services/core/httpClient.ts)统一解析 API 地址和凭据。章节订阅和 API 流式 POST 保留调用方取消信号。仅对同一任务重连，不能通过重建任务修复断流。单章进度在本轮内不倒退，服务端确认完成并核对章节和项目后才显示 100%。

[单章生成工作流](../../frontend/src/features/chapters/workflows/generationRuntime.ts)从同一次详情读取中保留正文和版本。[编辑器回填](../../frontend/src/features/chapters/editorGeneration.ts)核对所属项目、章节、原版本、标题和正文。当前编辑会话未变且草稿仍与原始内容一致时，已保存结果同步更新表单与保存版本。候选内容仅写入草稿，保留原版本供提交时检查。

## 任务状态与恢复

以下是几类不同的机制。一次请求可能同时产生业务记录和面向界面的进度信息，排障时先确定任务类别。

| 任务 | 当前记录与入口 | 变更时需要验证 |
| --- | --- | --- |
| 通用后台任务 | 默认[本地快照](../../backend-rs/src/tasks/persistence.rs)，可选[共享任务表](../../backend-rs/src/tasks/shared.rs)和[跨实例订阅](../../backend-rs/src/api/workflows/background_tasks/shared.rs) | 分别验证本地损坏恢复、共享领取、取消、旧执行者拒写和重订阅 |
| 单章后台与批量章节生成 | [任务表](../../backend-rs/src/models/batch_generation_task.rs)、[快照表](../../backend-rs/src/models/batch_generation_snapshot.rs)、[读取与恢复](../../backend-rs/src/services/chapters/batch_generation/read_context.rs) | 任务归属、取消与完成竞争、历史字段缺失、恢复后避免重复写章 |
| 全书自动创作 | [运行表](../../backend-rs/src/models/novel_autopilot_run.rs)、[步骤表](../../backend-rs/src/models/novel_autopilot_step_run.rs)、[持久化](../../backend-rs/src/services/novel_autopilot/repository.rs) | 运行版本、步骤领取、用户决策、旧执行者提交、启动时对账 |

### 排队中断与重启

[章节任务扫描](../../backend-rs/src/services/chapters/batch_generation/read_context/task_recovery_owner.rs)在 HTTP 服务绑定成功且有数据库时启动。每轮先检查 pending，再观察 running，各有独立的 ID 游标和 64 条候选额度，轮次之间等待 60 秒。各页按原始页尾 ID 推进，遇到短页后下轮从头开始。整页 SQL 查询失败保留对应游标。缺少时间依据或无法解码的记录保留原状，按页汇总告警。扫描周期和分页会影响发现时间。

pending 以任务创建时间和快照更新时间中的较晚值为准，超过 3 分钟才判定启动超时。两者都缺失时仍可查询和取消。PostgreSQL 后台扫描逐条使用 `FOR UPDATE SKIP LOCKED`，被占用的行留待游标回绕后再检查。单条事务失败不会阻止同页后续任务。详情和活动查询仍等待行锁，所有写入路径都在锁内重读快照并复核。

running 仅做后台只读诊断。启动时间或快照更新时间已在最近 15 分钟内的任务不占候选额度。扫描与查询共用活动时间规则，取任务启动时间、快照更新时间和运行状态中有效的 RFC 3339 `updated_at` 的最大值。超过 15 分钟未见活动时，后台只记录告警，原状态查询仍会在事务复核后执行超时迁移。

[等待模型时的执行权检查](../../backend-rs/src/services/chapters/generation/mod.rs)不写持久化心跳。静默等待和进程退出可能留下相同的时间记录。若要自动回收无人查询的 running 任务，需先设计跨实例存活证明，覆盖生成、分析重试和旧进程并存，防止旧轮次续期或正常执行者被误停。

### 任务和快照的一致性

详情、SSE、恢复预检、单章和批量活动查询以及后台扫描都用[同一条左连接查询](../../backend-rs/src/services/chapters/batch_generation/read_context/owned_task_read_state_owner.rs)读取每个任务及其可选快照。依赖既有的 `UNIQUE(batch_task_id)` 约束。只有快照主键为空才表示缺失，解码错误不能降级为空快照。活动列表按创建时间降序，空时间排在最后，同时间按任务 ID 升序。排序后沿用原有条数限制，先完整解码，再逐项复核超时。单章只为首个匹配章节的活动任务构建响应。

普通查询不加排他锁。疑似超时时仍在事务中先锁任务再重读快照，复核状态与时间，详情、SSE 和活动列表均使用锁内读取的这一对数据。每个任务的状态和进度来自同一版本，逐项复核可能发生在不同时间。恢复预检只读取数据，重新排队仍由写事务重新校验。

派发标识缺失、损坏或与本轮不符时，执行器拒绝领取。满足超时条件后任务转 failed，保留原检查点，由业务恢复入口重新校验并生成新派发标识。混合版本运行时，尚未升级的旧进程不会校验该标识。

后台扫描不会自动重放模型请求。running 仍按原读取路径检查 15 分钟无活动超时。批次超时时，若最新事件为 `analysis_started`，同一事务按检查点中的任务 ID、当前章节、项目和用户查找未领取的分析，仅将已超过自身 3 分钟排队期限的记录转为失败。缺少关联信息的旧快照不会按章节猜测任务。已领取的分析仍按独立规则处理。

[分析状态查询](../../backend-rs/src/services/chapters/analysis/runtime/query_owner.rs)对疑似超时的任务加锁，按最新状态和时间复核。只有实际完成超时迁移才返回 `auto_recovered=true`。通用任务租约和全书步骤对账各自独立。服务启动、掉电和模型计费之间没有恰好一次执行保证。

### 任务边界与验证范围

默认 `BACKGROUND_TASK_STORE=local` 仅适合单实例。设置为 `postgres` 前先完成[独立迁移](../../backend-rs/src/services/system/schema_migration_shared_tasks.sql)，所有实例使用同一数据库、存储模式和登录配置。升级和回退时先停止接收任务并处理完活动任务。两种存储之间没有自动导入或双写。详见[部署指南](../09-部署指南.md)。

- 同用户、项目、类型和非空请求指纹的活动记录共享一项任务。数据库时间控制 30 秒租约，执行者每 2 秒续租。接管使用行锁和新令牌，过期执行者不能提交进度、结果或分片。远程取消的协作信号由续租检测，已完成的外部调用无法撤销。
- 仅单段润色和三个灵感生成入口允许自动重跑。带可识别凭据字段的请求不保存重放参数。其他任务按恢复策略标记中断，整书任务通过 Run 的版本和 epoch 对账。过期任务记录无法解析时，用独立列重建失败提示并要求人工检查，后续任务可继续领取。模型调用可能重复计费。任务结果、检查点和可重放输入按敏感业务数据保护，终态清空重放输入。
- 共享 SSE 先订阅 PostgreSQL 通知再读快照，任务变化后按用户和游标重读，350 毫秒轮询兜底。短期分片保存在 PostgreSQL UNLOGGED 表，每项最多 200 条，仅读取最近 60 秒，定期清理。分片可能因断流、接管或数据库重启丢失。重连重读当前状态，不能依赖完整分片回放。已结束的任务收到迟到的进度更新时，向所属用户返回当前状态并保留终态。清理器每 30 秒按两小时及总量 2,000 条清理终态任务，保留活动任务。两次清理间总量可暂时高于 2,000 条。
- 批量章节使用[正文提交凭据](../../backend-rs/src/services/chapters/batch_generation/runtime_state/chapter_commit.rs)。正文、历史、字数与凭据一起提交，分析完成后更新检查点。中断后从已保存章节继续分析，用户修改正文时阻止自动覆盖。历史快照沿用原有兼容路径。运行中断仍需通过业务入口恢复，通用租约不接管独立批次。单章后台任务同样通过章节恢复入口继续，见上文的单章正文凭据。

### 正文安全与运行保护

[章节冲突、通用任务容量和运行指标](safety-capacity-monitoring.zh-CN.md)已接入新版编辑器、两种任务存储和管理员界面。旧客户端默认可继续无版本写入并收到升级提示。章节生成的创建和恢复共用独立数据库限额。共享模式下通用任务与模型并发配额跨实例生效。管理员可查看每实例的采样历史和最近告警。

### Rust 任务生命周期与数据库优化

[2026-12-22 P2 实施与对照](rust-database-optimization.zh-CN.md)记录通用任务状态写入、四类向导共用执行入口和单章、批量、恢复共用排队事务。当前迁移头为 `20261222_runtime_indexes`。管理员可核对实例连接预算、数据库等待和两类准入锁耗时。后续应优先复测高并发下的准入锁与真实数据分布，保留章节快照和全书运行各自的恢复契约。

### 业务负载与发布验收

[2026-12-22 本机候选基线](release-workload.zh-CN.md)记录并发编辑、润色、跨实例接管、默认单实例重启和备份还原。[运行风险复测](runtime-risks.zh-CN.md)单独记录跨实例通知与持续负载。项目还没有统一的性能放行阈值。

### 边界优化验收记录

以下结果对应 2026-12-21 的工作区，未连接业务库或外部模型，未部署。六阶段优化时的历史结果另列在下文。

| 范围 | 实测结果 |
| --- | --- |
| 后端 | Rust 工作区 2,186 项通过。默认跳过的 5 项另在 PostgreSQL 16 独立空库逐项通过，覆盖[共享任务与业务事务](../06-后端开发.md)。格式、Clippy、默认构建和 4 种精简功能组合检查通过 |
| 双进程 | 两个本机 Rust 进程并发提交同一延迟任务，HTTP 分别返回 201 和 200，任务 ID 相同。跨进程进度可见。停止执行进程后，本次观测到 31.3 秒后接管。重新订阅、远程取消、迟到进度保护和终态关闭通过。接管耗时为单次观测值 |
| 迁移 | Rust 从空库迁移到 `20261221_shared_tasks`，再次运行未执行 DDL。Alembic 在另一空库单独执行新增修订的升级、降级和再升级，核对两张表及四个显式索引。两份 Compose 配置的两种存储模式均通过解析 |
| 前端与支撑 | 前端 lint 和隔离构建通过，185 个分块的静态导入图无环。Python 工具、历史 API 和服务测试共 902 项通过。Rust 与 Python 复用[批量失败样本](../../backend/tests/test_tools/batch_terminal_cases.json)校验终态 |

## 推荐实施顺序

每一项都可单独评审。先记录现有行为，再做一项改动，验证后再推广。若改动影响兼容性，保留原调用入口并可独立回退。

| 阶段 | 首个可交付改动 | 验收依据 |
| --- | --- | --- |
| 1. 明确边界 | 给一个章节生成用例标明输入、状态写入者、事务、重试和前端消费者 | 能追踪请求到最终落库和重连后的 UI，列明失败路径 |
| 2. 合并明确重复 | 共用大纲基础参数、空响应和解析失败后的重试步骤，或统一自动创作的错误转换与领取结果读取 | 只重试一次，进度、取消、审计和错误不变。各流程保留自己的字段和权限判断 |
| 3. 精简测试准备 | 复用章节、数据库和运行时快照样本，保留测试独立预期 | 缺字段、旧版快照、异常与并发场景仍可独立失败，测试间无共享可变状态 |
| 4. 收敛复杂写入 | 按业务提取项目一致性修复、生成状态推进和重复事务步骤 | 检查写入行数与版本条件，模拟中途失败、取消和旧任务迟到，确认回滚与重试结果 |
| 5. 收拢前端功能 | 先按章节生成整理会话、轮询和进度展示，保持模块化 API | 切项目、刷新、断流重连、取消后不显示旧请求结果，任务中心与页面一致 |
| 6. 评估历史支撑 | 对每个 Python 适配器列出调用方、独有断言、Rust 等价验证、部署依赖 | 迁移、运维和回归依赖均查清并单独评审后再决定去留。CI 只运行部分用例不足以证明可删 |

### 工作区实施记录

以下记录对应当前工作区，可通过链接与测例复核。部署状态仍以发布记录为准。

| 阶段 | 实现与验证入口 |
| --- | --- |
| 1 | [批量生成用例](../05-代码结构.md)列出创建、正文、进度、取消、恢复和前端重查各自的写入边界 |
| 2 | [续写大纲](../../backend-rs/src/api/story/outlines.rs)共用流式收集和一次重试，扩写共用[基础字段](../../backend-rs/src/services/story/outline_expansion_generation.rs)。[自动创作仓储](../../backend-rs/src/services/novel_autopilot/repository.rs)统一数据库错误、配置错误和领取结果读取，原来分别有 10、7、6 处同名实现 |
| 3 | [生成测试样本](../../backend-rs/src/services/chapters/test_support.rs)仅在测试时编译，共用章节、独立数据库、执行配置和恢复快照。测试保留各自请求参数和断言 |
| 4 | [项目一致性](../../backend-rs/src/services/projects/manage/consistency.rs)按项目串行修复。[章节修复和润色](../../backend-rs/src/services/novel_autopilot/chapter_repository.rs)共用提交事务。[批量回归](../../backend-rs/src/services/chapters/batch_generation/runtime_state/tests.rs)检查回滚、重试竞争、取消和迟到进度 |
| 5 | [批量会话回归](../../frontend/e2e/chapter-batch-generation-session.spec.ts)覆盖刷新和取消，[单章回归](../../frontend/e2e/chapter-generation-runtime.spec.ts)覆盖断流和项目切换。页面与任务中心复用[进度计算](../../frontend/src/features/chapters/batch-generation/progressProjection.ts) |
| 6 | [Python 支撑评估](python-support.zh-CN.md)逐项列出适配器、消费者、独有断言、Rust 覆盖和部署依赖。保留历史支撑，尚未证明行为等价的场景单独评审 |

### 六阶段优化验收记录

以下数字仅对应六阶段优化时的工作区，按测试套件分别统计。测试使用合成数据与本地模型响应，未部署到生产。

| 范围 | 实测结果 |
| --- | --- |
| Rust | 工作区测试通过 2,179 项，默认跳过的 3 项另用 PostgreSQL 16 独立空库逐项通过。格式、编译和 Clippy 检查通过。执行方式见[后端开发](../06-后端开发.md) |
| 续写与事务 | 模拟模型流和 SQLite 验证首次成功、两种格式错误、重试、审计通道关闭、进度顺序和落库数量。故障注入覆盖创建、重试、恢复、项目修复和自动创作最终步骤失败时的回滚 |
| 前端 | 服务边界、文本、lint 和隔离构建通过。Playwright 过滤 `chapter- background-task- serial-polling` 通过 180 项。另 7 项[后台任务页面](../../frontend/e2e/background-task-pages.spec.ts)使用独立 Rust 服务、完成迁移的 PostgreSQL 16 和本地模型端点通过。断流重连采用模拟响应，当时构建提示 vendor 分块循环，后续验证见上文 |
| Python | 工具 77 项，历史 API 和服务 823 项通过。迁移图单头，评估表中的 20 个 Rust 测试均在全量测试中命中，详见[支撑评估](python-support.zh-CN.md) |

### 一个小改动如何落地

以[续写大纲](../../backend-rs/src/api/story/outlines.rs)为例。先覆盖空结果、非法 JSON、首次成功、重试成功和重试仍失败。将两种失败原因保留为不同的提示，共用一次流式请求、收集和清洗。对比调用次数、进度顺序、终态与写入结果。提取[基础参数](../../backend-rs/src/services/story/outline_expansion_generation.rs)时，保留[分段扩写](../../backend-rs/src/api/story/outlines/plot_expansion_owner.rs)独有的前文及起止位置。无需同时调整 URL、模型或全局目录。

## 度量与验证

前次工作区静态盘点覆盖三个主目录约 42.3 万行有效源码，其中测试及支撑约 19.3 万行，Rust 非测试约 13 万行。按词法排除空行、纯注释并识别测试模块，结果受工作区和分类方式影响。连续相同片段仅用于定位候选。移动文件、删除断言或改写历史迁移都不算优化收益。

评审记录建议包含改动前后重复规则的实现数、一次需求涉及的模块、可独立验证的行为、失败恢复结果和实测命令。按范围选择 [Rust 验证](../06-后端开发.md)、[前端验证](../07-前端开发.md)、[迁移检查](../08-数据库设计.md)。涉及真实 PostgreSQL 事务或流式重连时，注明使用的隔离环境和未验证项。
