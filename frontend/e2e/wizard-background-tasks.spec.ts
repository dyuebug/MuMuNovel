import { expect, test } from '@playwright/test';

import {
  assertSingleBackgroundTaskWindow,
  buildCreateTaskRequestPredicate,
  prepareAuthenticatedPage,
  requiresRealBackend,
  trackBackgroundTaskRequests,
  submitSelector,
} from './helpers/backgroundTaskSmoke';

test.describe('wizard background task smoke', () => {
  test.beforeEach(async ({ page, context }) => {
    test.skip(requiresRealBackend, 'requires E2E_REAL_BACKEND=1 and a reachable real backend');
    await prepareAuthenticatedPage(page, context);
  });

  test('creates one world-building task without polling storm', async ({ page }) => {
    const tracker = trackBackgroundTaskRequests(page);

    await page.goto('/wizard');
    await page.waitForLoadState('networkidle');

    const executionSettingsPanel = page.getByTestId('generation-execution-settings-panel');
    const executionSettingsInfo = page.getByTestId('generation-execution-settings-info');
    await expect(executionSettingsPanel).toBeVisible();
    await expect(executionSettingsInfo).toContainText('联网搜索或研究增强');
    await expect(executionSettingsInfo).toContainText('页面侧配置');

    const uniqueSuffix = Date.now().toString().slice(-6);
    await page.locator('#title').fill(`Smoke Novel ${uniqueSuffix}`);
    await page.locator('#description').fill('Playwright wizard smoke test for background tasks');
    await page.locator('#theme').fill('fantasy adventure');

    const observationStart = Date.now();
    const isWorldTask = buildCreateTaskRequestPredicate('wizard_world_building');
    const created = page.waitForResponse((response) => isWorldTask(response.request()));
    await page.locator(submitSelector).click();
    const response = await created;
    expect(response.ok()).toBeTruthy();
    const { task_id: taskId } = await response.json() as { task_id: string };
    expect(taskId).toBeTruthy();
    await page.waitForTimeout(8000);
    tracker.detach();

    // 快速模型可在观察窗口内完成世界观并推进到职业、角色等后续步骤。
    const creates = tracker.requests.filter((item) => item.timestamp >= observationStart && item.method === 'POST');
    expect(creates[0]?.taskType).toBe('wizard_world_building');
    expect(new Set(creates.map((item) => item.taskType)).size).toBe(creates.length);
    assertSingleBackgroundTaskWindow(
      tracker.requests.filter((item) => item.method !== 'POST' || item.taskType === 'wizard_world_building'),
      observationStart, 20, taskId,
    );
  });
});
