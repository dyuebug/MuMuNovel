# 前端服务层约定

运行时代码从具体的 `services/modules/*` 导入业务 API，底层传输复用 `services/core/httpClient.ts`。已有 `api.ts` 和 `modularApi.ts` 保留兼容导出。功能模块协调请求与状态，store 接收领域数据，服务层不反向依赖 store 或 features。

## 依赖方向

```text
页面与组件 → feature 的 hook / 协调器 → services/modules → services/core
                             └→ store → 选择器 → 界面
```

| 入口 | 负责 | 避免 |
| --- | --- | --- |
| [HTTP 客户端](../../frontend/src/services/core/httpClient.ts) | 请求配置、错误、取消识别 | 页面各自创建客户端 |
| [领域 API](../../frontend/src/services/modules/) | 请求路径、服务契约、响应类型 | 从 store 或 feature 读取当前用户操作 |
| [功能模块](../../frontend/src/features/) | 参数组装、请求归属、轮询停止和刷新 | 重复提交后用最后到达的响应覆盖新状态 |
| [store](../../frontend/src/store/) | 状态、选择器、同步变更 | 直接导入服务、发起远端 I/O |
| [兼容导出](../../frontend/src/services/modularApi.ts)与[旧入口](../../frontend/src/services/api.ts) | 维持已有命名导出和默认转发 | 新增运行时依赖或业务实现 |

## 修改示例

在页面或功能模块中按所在目录调整相对路径。

```ts
import { chapterBatchTaskApi } from '../services/modules/chapterBatchTasks'
import type { ChapterBatchGenerateResponse } from '../services/modules/chapterTaskTypes'
```

变更一个任务字段时，先核对 Rust 路由和服务输出，更新模块类型与解析，追踪状态同步和展示。回归缺省字段、失败、重复响应、切换项目和取消后的晚到响应。禁止把服务层返回的临时状态直接当作最终写入结果。

## 现有检查

在 `frontend/` 执行 `npm run validate:services`。它检查[兼容导出与依赖方向](../../frontend/scripts/check-service-facade.mjs)。`npm run lint` 和 `npm run build` 还会运行文本检查。涉及用户交互时补充对应 Playwright 用例。详见[前端指南](../07-前端开发.md)。
