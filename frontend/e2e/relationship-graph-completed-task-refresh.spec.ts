import { expect, test } from '@playwright/test';

import {
  fulfillJson,
  installCompletedTaskProjectShellMocks,
  seedCompletedTask,
} from './helpers/completedTaskPageMocks';

const projectId = 'relationship-graph-refresh-project';
const taskId = 'relationship-graph-refresh-task';
const markerKey = `background-task-refresh:relationship-graph:${taskId}`;

test('关系图谱在自动生成完成后重新读取共享角色、职业和关系数据', async ({ page }) => {
  await seedCompletedTask(page, {
    projectId,
    taskId,
    taskType: 'novel_book_autopilot',
  });
  await installCompletedTaskProjectShellMocks(page, projectId);

  let graphRequests = 0;
  let characterRequests = 0;
  let careerRequests = 0;

  await page.route(/\/api\/relationships\/types(?:\?.*)?$/, async (route) => {
    await fulfillJson(route, [{
      id: 1,
      name: '盟友',
      category: 'social',
      reverse_name: '盟友',
      icon: '',
    }]);
  });
  await page.route(`**/api/relationships/graph/${projectId}`, async (route) => {
    graphRequests += 1;
    await fulfillJson(route, { nodes: [], links: [] });
  });
  await page.route(`**/api/characters/project/${projectId}`, async (route) => {
    characterRequests += 1;
    await fulfillJson(route, { total: 0, items: [] });
  });
  await page.route(/\/api\/careers(?:\?.*project_id=.*)?$/, async (route) => {
    careerRequests += 1;
    await fulfillJson(route, { main_careers: [], sub_careers: [] });
  });

  await page.goto(`/project/${projectId}/relationships-graph`);

  await expect.poll(() => graphRequests).toBeGreaterThanOrEqual(2);
  await expect.poll(() => characterRequests).toBeGreaterThanOrEqual(2);
  await expect.poll(() => careerRequests).toBeGreaterThanOrEqual(2);
  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey))
    .toBe('1');
});
