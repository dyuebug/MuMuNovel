import { expect, test } from '@playwright/test';

import {
  fulfillJson,
  installCompletedTaskProjectShellMocks,
  seedCompletedTask,
} from './helpers/completedTaskPageMocks';

const projectId = 'character-refresh-project';
const taskId = 'character-refresh-task';
const markerKey = `background-task-refresh:characters:${taskId}`;

test('refreshes the shared character collection for a completed character task', async ({ page }) => {
  await seedCompletedTask(page, { projectId, taskId, taskType: 'character_generate' });
  await installCompletedTaskProjectShellMocks(page, projectId);

  let characterRequests = 0;
  await page.route('**/api/careers?**', async (route) => {
    await fulfillJson(route, { main_careers: [], sub_careers: [] });
  });
  await page.route(`**/api/characters/project/${projectId}`, async (route) => {
    characterRequests += 1;
    await fulfillJson(route, { total: 0, items: [] });
  });

  await page.goto(`/project/${projectId}/characters`);
  await expect(page.getByRole('button', { name: /智能生成角色/ }).first()).toBeVisible();
  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey))
    .toBe('1');

  expect(characterRequests).toBeGreaterThanOrEqual(1);
});
