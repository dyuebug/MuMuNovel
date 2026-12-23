# 页面目录

[前端开发](../../../docs/07-前端开发.md) · [路由表](../app/router/AppRouter.tsx) · [预加载策略](../routes/projectPageLoaders.ts)

每个页面目录使用短横线小写名，入口使用 `<Name>Page.tsx`。只有入口负责组合路由参数、会话和视图。界面内部的弹窗、列表、步骤和交互函数随所属页面放置。目录不自动生成 URL。

## 从 URL 找到页面

| 入口 | 源文件或目录 | 行为 |
| --- | --- | --- |
| `/login`、`/auth/callback` | [登录](login/LoginPage.tsx)、[回调](auth-callback/AuthCallbackPage.tsx) | 公开入口，回调处理重定向和首次密码设置 |
| `/`、`/projects` | [项目列表](projects/ProjectsPage.tsx) | 两条路由使用相同的保护和页脚。查询参数 `view` 选择项目、设置、MCP、模板或拆书视图 |
| `/wizard`、`/inspiration` | [向导](project-wizard/ProjectWizardPage.tsx)、[灵感](inspiration/InspirationPage.tsx) | 独立的项目创建流程 |
| `/settings`、`/mcp-plugins`、`/prompt-templates` | [设置](settings/SettingsPage.tsx)、[插件](mcp-plugins/McpPluginsPage.tsx)、[模板](prompt-templates/PromptTemplatesPage.tsx) | 同时支持独立路由和项目列表内嵌 |
| `/user-management` | [用户管理](user-management/UserManagementPage.tsx) | 用户写入状态与可选监控面板分别加载 |
| `/chapters/:chapterId/reader` | [独立阅读页](chapter-reader/ChapterReaderPage.tsx) | 与章节页内的[阅读弹窗](chapters/components/ChapterReader.tsx)分开 |
| `/project/:projectId` | [项目容器](project-detail/ProjectDetailPage.tsx) | 加载项目数据和菜单，默认进入 `world-setting` |

### 项目内页

- 设定与自动创作由 [world-setting](world-setting/WorldSettingPage.tsx) 和 [autopilot](novel-autopilot/NovelAutopilotPage.tsx) 承载。
- 人物资料包括 [careers](careers/CareersPage.tsx)、[characters](characters/CharactersPage.tsx)、[organizations](organizations/OrganizationsPage.tsx)、[relationships](relationships/RelationshipsPage.tsx) 和 [relationships-graph](relationship-graph/RelationshipGraphPage.tsx)。
- 内容编辑包括 [outline](outline/OutlinePage.tsx)、[chapters](chapters/ChaptersPage.tsx)、[chapter-analysis](chapter-analysis/ChapterAnalysisPage.tsx) 和 [foreshadows](foreshadows/ForeshadowsPage.tsx)。
- 风格与提示词由 [writing-styles](writing-styles/WritingStylesPage.tsx) 和 [prompt-workshop](prompt-workshop/PromptWorkshopPage.tsx) 承载。

[书架](projects/components/Bookshelf.tsx)和[拆书](projects/book-import/BookImport.tsx)是项目列表的内部视图。[赞助页](sponsor/SponsorPage.tsx)保留源码，当前没有挂载路由。

## 维护要点

- 新增入口时同时检查菜单、受保护路由、预加载与刷新恢复。可预加载的页面让路由与预取共用同一加载函数。默认预取列表仅包含其中一部分页面。
- 章节页的 `editor`、`generation`、`index-panel` 和 `helpers` 处理局部展示与交互。跨页面恢复和生成状态由 [features/chapters](../features/chapters/) 负责。
- 调整大纲首屏数量或空闲渲染时，检查 [调度 Hook](outline/useVisibleOutlineCount.ts) 的定时器回退，以及切换等长项目列表时是否取消旧任务。
