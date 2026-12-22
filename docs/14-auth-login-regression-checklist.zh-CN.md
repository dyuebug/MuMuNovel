# 登录与鉴权回归检查清单

## 背景

本清单用于回归以下高风险链路：登录、鉴权、redirect 传递、query/hash 保留、LinuxDO OAuth 回跳以及 backend `503` 降级提示。

本轮回归通过标准：
- `ProtectedRoute` 在未登录或服务不可用时表现正常
- `redirect` 参数与 `pathname + search + hash` 能被正确保留
- LinuxDO OAuth 登录不丢失原始跳转目标
- backend 返回 `401` / `503` 时前端有明确反馈

## 环境准备

使用[隔离部署](09-部署指南.md)和专用测试账户，确保已配置本地登录。默认 Compose 网关为 `http://localhost:8005`。下列手工步骤以该网关为例，测试 Vite 页面时统一替换为实际地址，并核对代理目标。

Windows 下可从根目录运行 [check-auth-flow.ps1](../check-auth-flow.ps1)。脚本从本地配置读取账号与密码，依赖 `curl.exe`。避免分享临时登录文件、Cookie 或未脱敏的输出。

```powershell
.\check-auth-flow.ps1 -BackendPort 8005 -SkipFrontend -SkipDockerReadyz
```

这条命令只测网关。另测开发代理时，去掉 `-SkipFrontend` 并用 `-FrontendPort` 指定实际端口。OAuth 需要已配置的回调环境，未运行时单独记录。

## 回归范围

1. 未登录访问受保护页面
2. 账号密码登录成功
3. 账号密码登录失败
4. 登录成功后刷新页面
5. query/hash 保留与回跳
6. LinuxDO OAuth 登录与回跳
7. 退出登录
8. backend `503` 降级与提示

---

## 用例 1：未登录访问受保护页面

### 操作
1. 直接访问 `http://localhost:8005/projects`
2. 确保当前无有效 Cookie 或 token

### 预期
- 自动跳转至 `/login`
- URL 中包含 `redirect` 参数
- 不出现空白页或无限 loading

---

## 用例 2：账号密码登录成功

### 操作
1. 停留在登录页
2. 输入测试用户名
3. 输入该测试账号的正确密码
4. 提交登录

### 预期
- 跳转回原始目标页面
- 会话状态被正确写入
- 首屏无异常闪烁

---

## 用例 3：账号密码登录失败

### 操作
1. 访问 `http://localhost:8005/login`
2. 输入测试用户名
3. 输入错误密码
4. 提交

### 预期
- 留在登录页
- 显示明确的失败提示
- 不写入无效会话

---

## 用例 4：登录后刷新页面

### 操作
1. 完成正常登录
2. 在 `/projects` 页面刷新

### 预期
- 仍保持登录状态
- 不被误重定向回 `/login`

---

## 用例 5：query/hash 保留

### 操作
1. 登出或清空会话
2. 访问 `http://localhost:8005/projects?tab=all#toolbar`
3. 完成登录

### 预期
- 登录后返回同一个 query/hash 地址
- `?tab=all` 与 `#toolbar` 均保留

---

## 用例 6：LinuxDO OAuth 登录

### 操作
1. 退出当前会话
2. 访问 `http://localhost:8005/projects?tab=all#toolbar`
3. 点击 LinuxDO OAuth 登录
4. 完成 OAuth 授权回跳

### 预期
- 能正确进入 `/auth/callback`
- 回跳后仍然保持原始 redirect
- 不出现回跳循环

---

## 用例 7：退出登录

### 操作
1. 先登录
2. 执行退出
3. 再次访问受保护页面

### 预期
- 会话被清理
- 重定向回登录页
- 不保留过期 redirect 状态

---

## 用例 8：backend `503` 降级

### 操作
1. 在隔离测试中模拟鉴权接口返回 503，保持前端页面可访问
2. 刷新受保护页面或检查登录状态

### 预期
- 前端能感知服务不可用
- `ProtectedRoute` 显示 fallback 或明确提示
- 不出现空白页或无限重试

## 完成标准

- 上述 8 个场景全部通过
- query/hash 保留正确
- LinuxDO OAuth 回跳正确
- `503` 降级行为正确

## 附加建议

- 可配合执行 `npm run build`
- 可配合执行 `npm run lint`
- 使用 `npm run e2e:auth` 运行已有 Playwright 登录用例
