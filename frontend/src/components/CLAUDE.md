# 跨页面组件

[页面地图](../pages/CLAUDE.md) · [前端开发](../../../docs/07-前端开发.md)

应用级界面和多个页面共用的展示组件放在此目录。新增单页功能时先放入所属页面，确认有相同的输入、交互和生命周期后再共享。

| 职责 | 实现 | 修改时检查 |
| --- | --- | --- |
| 路由保护 | [ProtectedRoute](ProtectedRoute.tsx) | 认证失败和返回 URL 中的查询、锚点 |
| 全局任务 | [BackgroundTaskCenter](BackgroundTaskCenter.tsx) | 挂载与订阅归属，避免重复轮询 |
| 生成设置 | [GenerationExecutionSettings](GenerationExecutionSettings.tsx) | 向导与灵感模式对选项和默认值的消费 |
| 编号提示 | [GuideSteps](GuideSteps.tsx) | 主色、普通和次要文字，拆书步骤保留独立行高 |
| 统计卡片 | [SummaryColumns](SummaryColumns.tsx) | 调用方提供数据和外层 Row，长值按页面设置换行 |
| 主题 | [ThemeSwitch](ThemeSwitch.tsx)、[透明度](../theme/alphaColor.ts) | 主题令牌与 CSS 变量，避免按固定色值推算 |

## 页面私有组件

- [章节编辑器](../pages/chapters/editor/)、[批量生成](../pages/chapters/generation/)和[悬浮索引](../pages/chapters/index-panel/)共用章节页会话。关闭浮层只清理视图资源，取消任务由明确的用户操作触发。
- [大纲预览](../pages/outline/components/)、[角色表单](../pages/characters/components/)与[关系图](../pages/relationship-graph/)各自管理展示状态和数据转换。
- [拆书步骤](../pages/projects/book-import/)与[项目导入和导出](../pages/projects/components/)分别维护进度及表单。

共享组件接收类型明确的参数。跨页状态由 store 或 feature 维护，API 和 SSE 传输由服务模块管理。应用路由和全局延迟功能分别见 [AppRouter](../app/router/AppRouter.tsx) 和 [AppDeferredFeatures](../app/providers/AppDeferredFeatures.tsx)。
