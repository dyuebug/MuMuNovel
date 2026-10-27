import { expect, test } from '@playwright/test';

import {
  fulfillJson,
  installCompletedTaskProjectShellMocks,
  seedCompletedTask,
} from './helpers/completedTaskPageMocks';

test('refreshes careers for a completed career generation task', async ({ page }) => {
  const projectId = 'career-refresh-project';
  const taskId = 'career-refresh-task';
  const markerKey = `background-task-refresh:careers:${taskId}`;
  await seedCompletedTask(page, { projectId, taskId, taskType: 'careers_generate_system' });
  await installCompletedTaskProjectShellMocks(page, projectId);

  let careerRequests = 0;
  await page.route('**/api/careers?**', async (route) => {
    careerRequests += 1;
    await fulfillJson(route, { main_careers: [], sub_careers: [] });
  });

  await page.goto(`/project/${projectId}/careers`);
  await expect(page.getByRole('button', { name: /智能生成新职业/ }).first()).toBeVisible();
  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey))
    .toBe('1');

  expect(careerRequests).toBeGreaterThanOrEqual(2);
});

test('deduplicates the career restore lookup across React rerenders', async ({ page }) => {
  const projectId = 'career-restore-dedup-project';
  await installCompletedTaskProjectShellMocks(page, projectId);

  let activeTaskRequests = 0;
  let releaseActiveTasks: (() => void) | undefined;
  const activeTasksReleased = new Promise<void>((resolve) => {
    releaseActiveTasks = resolve;
  });
  await page.route('**/api/background-tasks?**', async (route) => {
    const requestUrl = new URL(route.request().url());
    if (
      requestUrl.searchParams.get('active_only') !== 'true'
      || requestUrl.searchParams.get('project_id') !== projectId
    ) {
      await fulfillJson(route, { total: 0, items: [] });
      return;
    }
    activeTaskRequests += 1;
    await activeTasksReleased;
    await fulfillJson(route, { total: 0, items: [] });
  });
  await page.route('**/api/careers?**', async (route) => {
    await fulfillJson(route, { main_careers: [], sub_careers: [] });
  });

  await page.goto(`/project/${projectId}/careers`);
  await expect(page.getByRole('button', { name: /智能生成新职业/ }).first()).toBeVisible();
  await expect.poll(() => activeTaskRequests).toBe(1);
  await page.waitForTimeout(500);
  expect(activeTaskRequests).toBe(1);

  releaseActiveTasks?.();
  await page.waitForTimeout(200);
  expect(activeTaskRequests).toBe(1);
});

test('refreshes outlines and project metadata for a completed outline generation task', async ({ page }) => {
  const projectId = 'outline-refresh-project';
  const taskId = 'outline-refresh-task';
  const markerKey = `background-task-refresh:outline-generate:${taskId}`;
  await seedCompletedTask(page, { projectId, taskId, taskType: 'outline_generate' });
  const shellApi = await installCompletedTaskProjectShellMocks(page, projectId);

  let outlineRequests = 0;
  await page.route(`**/api/outlines/project/${projectId}`, async (route) => {
    outlineRequests += 1;
    await fulfillJson(route, { total: 0, items: [] });
  });
  await page.route(`**/api/characters/project/${projectId}`, async (route) => {
    await fulfillJson(route, { total: 0, items: [] });
  });

  await page.goto(`/project/${projectId}/outline`);
  await expect(page.getByRole('button', { name: /智能生成.*大纲/ }).first()).toBeVisible();
  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey))
    .toBe('1');

  expect(outlineRequests).toBeGreaterThanOrEqual(1);
  expect(shellApi.counts().projectRequests).toBeGreaterThanOrEqual(2);
});
