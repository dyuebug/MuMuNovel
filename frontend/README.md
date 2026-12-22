# MuMuNovel Frontend

MuMuNovel 的前端基于 React、TypeScript 与 Vite，负责项目管理、章节创作、大纲生成、后台任务中心、提示词工坊与设置管理等页面能力。

## 快速开始

```bash
cd frontend
npm ci
npm run dev
```

本地 Vite 代理 `/api`，连接默认 Compose 网关时按[环境搭建](../docs/02-环境搭建.md)指定目标。

## 常用命令

```bash
cd frontend
npm run dev
npm run build
npm run build:analyze
npm run lint
npm run e2e
npm run e2e:auth
```

## 目录概览

```text
frontend/
├── src/
│   ├── app/                  # 路由与延迟挂载
│   ├── features/             # 功能状态、请求协调和专用 UI
│   ├── pages/                # 页面
│   ├── components/           # 组件与业务面板
│   ├── services/             # HTTP 客户端、模块化 API、兼容门面
│   ├── store/                # Zustand 状态与事件协作
│   ├── utils/                # SSE、session、通用工具
│   ├── routes/               # 懒加载与路由辅助
│   └── theme/                # 主题系统
├── e2e/                      # Playwright 用例
├── scripts/                  # 构建与分析脚本
└── package.json
```

## 服务层导入规范

运行时代码从具体的 `services/modules/*` 导入业务 API，底层传输复用 `services/core/httpClient.ts`。已有 `api.ts` 和 `modularApi.ts` 保留兼容导出。功能模块协调请求与状态，store 接收领域数据，服务层不反向依赖 store 或 features。

```ts
import { projectApi } from '../services/modules/projects'
import { chapterApi } from '../services/modules/chapters'
```

在 `frontend/` 运行 `npm run validate:services`。查看[导入规则](../docs/architecture/frontend-service-layer-conventions.zh-CN.md)和[前端开发](../docs/07-前端开发.md)。

## 构建与产物

- `npm run build` 会执行 TypeScript 构建并产出前端静态文件
- Vite 产物输出到 `../backend/static`
- 修改构建配置时，需要同时考虑后端静态托管行为

## Lint 与测试

- `npm run lint`：执行 ESLint 检查，包括服务层导入约束
- `npm run e2e`：运行 Playwright E2E
- `npm run e2e:auth`：运行最小登录回归集

运行源码模式 E2E 并连接已部署的 Rust 网关时，可保留 `5175` 的源码页面，
仅将 `/api` 代理到部署入口：

```powershell
$env:E2E_API_BASE_URL = 'http://127.0.0.1:8005'
npx playwright test --workers=1
```

以下真实后端相关 E2E 仅在设置 `E2E_REAL_BACKEND=1` 时运行更有意义：

```bash
E2E_REAL_BACKEND=1 npx playwright test \
  e2e/wizard-background-tasks.spec.ts \
  e2e/inspiration-resume.spec.ts \
  e2e/inspiration-web-research-payload.spec.ts \
  --reporter=line
```

## 开发建议

- 页面尽量复用 `services`、`store`、`utils` 中已有能力，不要在页面里散落裸 `fetch`
- 长任务相关改动要同时检查进度展示、恢复链路、取消逻辑与错误提示
- 新增 API 时优先放入语义最接近的 `src/services/modules/*.ts`
- 修改响应结构时，要同时回看消费页面、组件、store hook 与 E2E
