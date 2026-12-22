// 仅从父进程的标准输入读取本轮临时账号，不写入命令行和报告。
import { readFileSync } from 'node:fs';
import { chromium, expect } from '@playwright/test';

const { url, project, username, password } = JSON.parse(readFileSync(0, 'utf8'));
if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(url)) throw new Error('Local gateway required');
const browser = await chromium.launch();
try {
  const page = await browser.newPage({ baseURL: url, locale: 'zh-CN' });
  const errors = [];
  page.on('pageerror', error => errors.push(error.name));
  await page.route('**/*', route => {
    const origin = new URL(route.request().url()).origin;
    return origin === url ? route.continue() : route.abort();
  });
  await page.addInitScript(() => localStorage.setItem('announcement_hide_forever', 'true'));
  await page.goto('/login');
  await page.locator('input[autocomplete="username"]').fill(username);
  await page.locator('input[autocomplete="current-password"]').fill(password);
  const loggedIn = page.waitForResponse(response =>
    response.url().endsWith('/api/auth/local/login') && response.status() === 200);
  await page.locator('button[type="submit"]').click();
  await loggedIn;
  await page.waitForURL(current => current.pathname !== '/login');
  await page.goto('/project/' + project + '/chapters');
  const chapter = page.getByText(/第1章：第1章|#1 第1章/).first();
  await expect(chapter).toBeVisible({ timeout: 15000 });
  await page.reload();
  await expect(chapter).toBeVisible({ timeout: 15000 });
  expect(errors).toEqual([]);
  console.log(JSON.stringify({ chromium: browser.version(), login: true, chapter_reload: true }));
} finally {
  await browser.close();
}
