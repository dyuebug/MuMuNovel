import { expect, test, type Page } from '@playwright/test';

import {
  fulfillJson,
  installCompletedTaskProjectShellMocks,
  seedCompletedTask,
} from './helpers/completedTaskPageMocks';

const projectId = 'organization-refresh-project';
const taskId = 'organization-refresh-task';
const markerKey = `background-task-refresh:organizations:${taskId}`;

const seedCompletedOrganizationTask = async (page: Page) => {
  await seedCompletedTask(page, { projectId, taskId, taskType: 'organization_generate' });
};

const installApiMocks = async (
  page: Page,
  options: {
    delaySecondOrganizationRequest?: boolean;
    failSecondOrganizationRequest?: boolean;
  } = {},
) => {
  let organizationRequests = 0;
  let characterRequests = 0;
  let releaseDelayedOrganizationRequest: (() => void) | undefined;
  let resolveDelayedOrganizationRequestStarted: (() => void) | undefined;
  const delayedOrganizationRequest = new Promise<void>((resolve) => {
    releaseDelayedOrganizationRequest = resolve;
  });
  const delayedOrganizationRequestStarted = new Promise<void>((resolve) => {
    resolveDelayedOrganizationRequestStarted = resolve;
  });

  await installCompletedTaskProjectShellMocks(page, projectId);
  await page.route(`**/api/organizations/project/${projectId}`, async (route) => {
    organizationRequests += 1;
    if (options.delaySecondOrganizationRequest && organizationRequests === 2) {
      resolveDelayedOrganizationRequestStarted?.();
      await delayedOrganizationRequest;
    }
    if (options.failSecondOrganizationRequest && organizationRequests === 2) {
      await fulfillJson(route, { detail: 'temporary organization refresh failure' }, 503);
      return;
    }
    await fulfillJson(route, []);
  });
  await page.route(`**/api/characters/project/${projectId}`, async (route) => {
    characterRequests += 1;
    await fulfillJson(route, { total: 0, items: [] });
  });

  return {
    counts: () => ({ organizationRequests, characterRequests }),
    releaseDelayedOrganizationRequest: () => releaseDelayedOrganizationRequest?.(),
    waitForDelayedOrganizationRequest: () => delayedOrganizationRequestStarted,
  };
};

test.describe('organization completed task refresh', () => {
  test('refreshes organization rows and the shared character collection before marking handled', async ({ page }) => {
    await seedCompletedOrganizationTask(page);
    const api = await installApiMocks(page);

    await page.goto(`/project/${projectId}/organizations`);
    await expect(page.getByRole('button', { name: '刷新组织' })).toBeVisible();
    await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey))
      .toBe('1');

    expect(api.counts().organizationRequests).toBeGreaterThanOrEqual(2);
    // 页面刷新会复用仍在进行中的项目集合请求，最少一次即可，不能要求重复请求。
    expect(api.counts().characterRequests).toBeGreaterThanOrEqual(1);
  });

  test('retries both refreshes and delays the handled marker after a transient organization failure', async ({ page }) => {
    await seedCompletedOrganizationTask(page);
    const api = await installApiMocks(page, { failSecondOrganizationRequest: true });

    await page.goto(`/project/${projectId}/organizations`);
    await expect(page.getByRole('button', { name: '刷新组织' })).toBeVisible();
    await expect.poll(() => api.counts().organizationRequests).toBeGreaterThanOrEqual(2);
    expect(await page.evaluate((key) => sessionStorage.getItem(key), markerKey)).toBeNull();

    await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey), {
      timeout: 7000,
    }).toBe('1');
    expect(api.counts().organizationRequests).toBeGreaterThanOrEqual(3);
    // 重试最终应获得第二份集合快照，但不应按每个刷新 owner 各发一次请求。
    expect(api.counts().characterRequests).toBeGreaterThanOrEqual(2);
  });

  test('does not mark a completed task handled after its page refresh becomes stale', async ({ page }) => {
    await seedCompletedOrganizationTask(page);
    const api = await installApiMocks(page, { delaySecondOrganizationRequest: true });

    await page.goto(`/project/${projectId}/organizations`);
    await expect(page.getByRole('button', { name: '刷新组织' })).toBeVisible();
    await api.waitForDelayedOrganizationRequest();

    await page.goto('/projects');
    api.releaseDelayedOrganizationRequest();
    await page.waitForTimeout(100);

    expect(await page.evaluate((key) => sessionStorage.getItem(key), markerKey)).toBeNull();
  });
});
