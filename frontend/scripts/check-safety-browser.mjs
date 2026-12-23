// 仅在隔离部署运行。网络证据使用白名单，不导出 Cookie、请求正文或 URL 参数。
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium, expect } from '@playwright/test';

const { url, project, chapter, username, password, out } = JSON.parse(readFileSync(0, 'utf8'));
if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(url)) throw new Error('Local gateway required');
const browser = await chromium.launch();
const requests = [];
const errors = [];
const checks = {};
const target = '/api/chapters/' + chapter;
const edit = page => page.getByRole('button', { name: /编\s*辑/ }).first();
const body = page => page.locator('textarea[id$="content"]:visible');
const save = page => page.getByRole('button', { name: '保存更改' });
const shot = (page, name) => page.screenshot({ path: join(out, name + '.png'), animations: 'disabled' });
const updates = page => page.waitForResponse(r => r.request().method() === 'PUT' && new URL(r.url()).pathname === target);
const first = '码头的灯亮了。林深拆开信，看见纸上只有一行字。\n\n“请在明天的潮水退去前回来。”';
const stale = '雾气笼住海面。她在灯塔附近等了很久，终于听见脚步声。';

async function session(name) {
  const page = await browser.newPage({ baseURL: url, locale: 'zh-CN', viewport: { width: 1440, height: 1000 } });
  page.setDefaultTimeout(12000);
  page.on('pageerror', e => errors.push(e.name));
  await page.route('**/*', route => new URL(route.request().url()).origin === url ? route.continue() : route.abort());
  await page.addInitScript(() => localStorage.setItem('announcement_hide_forever', 'true'));
  await page.goto('/login');
  await page.locator('input[autocomplete="username"]').fill(username);
  await page.locator('input[autocomplete="current-password"]').fill(password);
  await page.locator('button[type="submit"]').click();
  await page.waitForURL(current => current.pathname !== '/login');
  page.on('response', response => {
    const request = response.request();
    const path = new URL(response.url()).pathname;
    if (![target, '/api/admin/runtime-metrics', '/health/db-sessions', '/api/background-tasks'].includes(path)
        && !/^\/api\/background-tasks\/[^/]+\/(stream|cancel)$/.test(path)) return;
    const timing = request.timing();
    const row = { session: name, method: request.method(),
      path: path.replace(target, '/api/chapters/:id').replace(/background-tasks\/[^/]+\//, 'background-tasks/:id/'),
      status: response.status(), type: response.headers()['content-type']?.split(';')[0],
      headers_ms: Math.round(timing.responseStart * 10) / 10 };
    if (request.method() === 'PUT') row.has_revision = Boolean(request.postDataJSON().expected_revision);
    requests.push(row);
  });
  await page.goto('/project/' + project + '/chapters');
  active = page;
  await expect(page.getByText(/第1章：第1章|#1 第1章/).first()).toBeVisible();
  if (name === 'A') {
    await expect(page.getByText('目标章数', { exact: true }).locator('..')).toContainText('未设置');
    await expect(page.getByText('已载入 2 个章节', { exact: true })).toBeVisible();
    checks.chapter_counts = true;
    await shot(page, '00-chapters');
  }
  await edit(page).click();
  await expect(body(page)).toBeVisible();
  return page;
}

let active;
try {
  const a = active = await session('A');
  const b = active = await session('B');
  await expect(body(b)).toHaveValue(await body(a).inputValue());
  await body(b).fill(stale);
  await body(a).fill(first);
  const write = updates(a);
  await save(a).click();
  expect((await write).status()).toBe(200);
  await expect(body(a)).toHaveCount(0);
  await b.reload();
  await edit(b).click();
  await expect(body(b)).toHaveValue(stale);
  checks.draft_after_reload = true;
  const conflict = updates(b);
  await save(b).click();
  const response = await conflict;
  expect(response.status()).toBe(409);
  expect((await response.json()).code).toBe('chapter_revision_conflict');
  await expect(b.getByText('服务器最新版', { exact: true })).toBeVisible();
  await expect(b.getByText('本地草稿', { exact: true })).toBeVisible();
  await shot(b, '01-conflict');
  await edit(a).click();
  await expect(body(a)).toHaveValue(first);
  await expect(body(b)).toHaveValue(stale);
  checks.stale_write = 409;
  await b.getByRole('button', { name: '保留草稿，继续合并' }).click();
  const merged = first + '\n\n' + stale;
  await body(b).fill(merged);
  const mergedWrite = updates(b);
  await save(b).click();
  expect((await mergedWrite).status()).toBe(200);
  await expect(body(b)).toHaveCount(0);
  await a.reload();
  await edit(a).click();
  await expect(body(a)).toHaveValue(merged);
  await body(a).scrollIntoViewIfNeeded();
  await shot(a,'02-merged');
  checks.manual_merge = true;
  active = b;
  await b.goto('/user-management');
  const panel = b.getByTestId('runtime-metrics');
  await expect(panel.getByText('正文版本冲突')).toBeVisible();
  const probe = await b.evaluate(async () => {
    const stats = await (await fetch('/health/db-sessions')).json();
    const path = '/api/background-tasks';
    const enqueue = text => fetch(path, {method:'POST',headers:{'Content-Type':'application/json'},
      body:JSON.stringify({task_type:'polish_text',payload:{text,not_before:new Date(Date.now()+240000).toISOString()}})});
    const firstTask = await (await enqueue('延迟甲')).json();
    const secondTask = await (await enqueue('延迟乙')).json();
    const blocked = await enqueue('延迟丙');
    const active = await (await fetch('/api/admin/runtime-metrics')).json();
    for (const task of [firstTask, secondTask]) {
      await fetch(path+'/'+task.task_id+'/cancel', {method:'POST',headers:{'Content-Type':'application/json'},body:'{}'});
    }
    return { pool: stats.session_stats, active:active.tasks.active, status:blocked.status, scope:(await blocked.json()).scope };
  });
  expect(probe.status).toBe(429);
  expect(probe.scope).toBe('user');
  expect(probe.active).toBe(2);
  expect(probe.pool.total).toBeGreaterThan(0);
  expect(probe.pool.active+probe.pool.idle).toBe(probe.pool.total);
  checks.capacity = probe;
  const stream = b.evaluate(async () => {
    const path = '/api/background-tasks';
    const task = await (await fetch(path, {method:'POST',headers:{'Content-Type':'application/json'},
      body:JSON.stringify({task_type:'polish_text',payload:{text:'浏览器流式润色'}})})).json();
    const sse = await fetch(path+'/'+task.task_id+'/stream');
    const text = await sse.text();
    return text.split('\n').filter(line=>line.startsWith('data:')).map(line=>JSON.parse(line.slice(5)).type);
  });
  await expect.poll(() => requests.some(r => r.type === 'text/event-stream'), { intervals: [30,60,100] }).toBe(true);
  await panel.getByRole('button',{name:'刷新指标'}).click();
  await expect(panel.getByText(/SSE 订阅 1/)).toBeVisible();
  await shot(b,'03-monitor');
  checks.sse = await stream;
  expect(checks.sse.slice(-2)).toEqual(['result','done']);
  await panel.getByRole('button',{name:'刷新指标'}).click();
  await expect(panel.getByText(/SSE 订阅 0/)).toBeVisible();
  const refresh = await b.waitForResponse(r => new URL(r.url()).pathname === '/api/admin/runtime-metrics');
  expect(refresh.status()).toBe(200);
  const latest = await refresh.json();
  expect([latest.tasks.active, latest.tasks.sse_subscriptions, latest.model.in_flight, latest.model.waiting])
    .toEqual([0, 0, 0, 0]);
  checks.auto_refresh = true;
  expect(latest.database.budget).toMatchObject({instances:2, business:20, model:2, listener:1, planned:46});
  await expect(panel.getByText(/连接预算 46/)).toBeVisible();
  await expect(panel.getByText(/当前库锁等待/)).toBeVisible();
  checks.database_budget = true;
  await expect(panel.getByText('章节生成任务')).toBeVisible();
  await expect(panel.getByText('正文兼容模式')).toBeVisible();
  await expect(panel.getByText(/共享模型配额/)).toBeVisible();
  await expect(panel.getByText(/最近告警/)).toBeVisible({timeout:12000});
  const history = panel.getByText(/采样历史/);
  await history.click();
  await expect(panel.locator('tbody tr').filter({hasText:'容量拒绝'}).first()).toBeVisible({timeout:12000});
  await panel.screenshot({path:join(out,'05-history.png'),animations:'disabled'});
  await history.click();
  checks.history = true;
  await b.setViewportSize({width:390,height:844});
  await panel.scrollIntoViewIfNeeded();
  await panel.screenshot({path:join(out,'04-mobile.png'),animations:'disabled'});
  expect(await panel.evaluate(el => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
  checks.mobile = true;
  expect(requests.filter(r=>r.method==='PUT').map(r=>[r.status,r.has_revision])).toEqual([[200,true],[409,true],[200,true]]);
  expect(requests.filter(r=>r.status>=500)).toHaveLength(0);
  expect(errors).toEqual([]);
  checks.passed = true;
} catch (error) {
  if (active) await shot(active,'failure');
  throw error;
} finally {
  writeFileSync(join(out,'network.json'),JSON.stringify({chromium:browser.version(),checks,errors,requests},null,2)+'\n');
  await browser.close();
}
