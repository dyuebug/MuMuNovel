import { expect, test, type Page } from '@playwright/test';

import {
  fulfillJson,
  installCompletedTaskProjectShellMocks,
} from './helpers/completedTaskPageMocks';

const installBatchGenerationSessionMocks = async (
  page: Page,
  projectId: string,
  options: {
    delayActiveTaskResponse?: boolean;
    delayStatusResponse?: boolean;
  } = {},
) => {
  const taskId = `${projectId}-batch-task`;
  let activeTaskRequests = 0;
  let statusRequests = 0;
  let releaseActiveTaskResponse: (() => void) | undefined;
  let releaseStatusResponse: (() => void) | undefined;
  let markActiveTaskRequestStarted: (() => void) | undefined;
  let markStatusRequestStarted: (() => void) | undefined;
  const activeTaskResponseReleased = new Promise<void>((resolve) => {
    releaseActiveTaskResponse = resolve;
  });
  const statusResponseReleased = new Promise<void>((resolve) => {
    releaseStatusResponse = resolve;
  });
  const activeTaskRequestStarted = new Promise<void>((resolve) => {
    markActiveTaskRequestStarted = resolve;
  });
  const statusRequestStarted = new Promise<void>((resolve) => {
    markStatusRequestStarted = resolve;
  });

  await page.addInitScript(() => {
    if (sessionStorage.getItem('batch-session-initialized')) return;
    localStorage.clear();
    sessionStorage.clear();
    sessionStorage.setItem('batch-session-initialized', '1');
    localStorage.setItem('announcement_hide_forever', 'true');
  });
  await installCompletedTaskProjectShellMocks(page, projectId);
  await page.route((url) => url.pathname === `/api/chapters/project/${projectId}`, async (route) => {
    await fulfillJson(route, {
      total: 1,
      items: [{
        id: 'chapter-1',
        project_id: projectId,
        chapter_number: 1,
        title: 'Chapter 1',
        content: 'Generated chapter content.',
        summary: '',
        status: 'completed',
        word_count: 3,
        created_at: '2026-08-12T00:00:00Z',
        updated_at: '2026-08-12T00:00:00Z',
      }],
    });
  });
  await page.route(`**/api/outlines/project/${projectId}`, async (route) => {
    await fulfillJson(route, { total: 0, items: [] });
  });
  await page.route('**/api/chapters/analysis/status/batch', async (route) => {
    await fulfillJson(route, { items: {} });
  });
  await page.route(`**/api/chapters/project/${projectId}/batch-generate/active`, async (route) => {
    activeTaskRequests += 1;
    markActiveTaskRequestStarted?.();
    if (options.delayActiveTaskResponse) {
      await activeTaskResponseReleased;
    }
    await fulfillJson(route, {
      has_active_task: true,
      task: {
        batch_id: taskId,
        status: 'running',
        total: 3,
        completed: 0,
        current_chapter_number: 1,
        checkpoint: { progress: 10 },
        created_at: '2026-08-12T00:00:00Z',
      },
    });
  });
  await page.route(`**/api/chapters/batch-generate/${taskId}/status`, async (route) => {
    statusRequests += 1;
    markStatusRequestStarted?.();
    if (options.delayStatusResponse) {
      await statusResponseReleased;
    }
    await fulfillJson(route, {
      batch_id: taskId,
      status: 'running',
      total: 3,
      completed: 0,
      current_chapter_number: 1,
      checkpoint: { progress: 10 },
      failed_chapters: [],
      created_at: '2026-08-12T00:00:00Z',
    });
  });

  return {
    counts: () => ({ activeTaskRequests, statusRequests }),
    releaseActiveTaskResponse: () => releaseActiveTaskResponse?.(),
    releaseStatusResponse: () => releaseStatusResponse?.(),
    waitForActiveTaskRequest: () => activeTaskRequestStarted,
    waitForStatusRequest: () => statusRequestStarted,
  };
};

test.describe('chapter batch generation session', () => {
  test('polls immediately after restoring an active batch task', async ({ page }) => {
    const projectId = 'batch-session-immediate-project';
    const api = await installBatchGenerationSessionMocks(page, projectId);

    await page.goto(`/project/${projectId}/chapters`);
    await api.waitForActiveTaskRequest();
    await expect.poll(() => api.counts().statusRequests, {
      timeout: 1500,
      intervals: [50, 100, 200],
    }).toBeGreaterThanOrEqual(1);
    await expect(page.getByText('正在生成第 1 / 3 章')).toBeVisible();
    await page.waitForTimeout(300);
    expect(api.counts().statusRequests).toBe(1);
    await expect(page.getByText('Restored the active batch generation task.')).toHaveCount(1);
  });

  test('restores after reload and ignores a pending poll after cancellation', async ({ page }) => {
    const projectId = 'batch-session-cancel-project';
    const taskId = `${projectId}-batch-task`;
    const api = await installBatchGenerationSessionMocks(page, projectId, { delayStatusResponse: true });
    await page.route(`**/api/chapters/batch-generate/${taskId}/cancel`, (route) => fulfillJson(route, {
      batch_id: taskId, completed_chapters: 0, total_chapters: 3, message: '任务已取消',
    }));
    await page.goto(`/project/${projectId}/chapters`);
    await api.waitForStatusRequest();
    await page.reload();
    await expect.poll(() => api.counts().statusRequests).toBeGreaterThanOrEqual(2);
    const progress = page.getByText('正在生成第 1 / 3 章');
    await expect(progress).toBeVisible();
    await page.getByRole('button', { name: '取消任务', exact: true }).click();
    await page.getByRole('button', { name: '停止任务', exact: true }).click();
    await expect(progress).toBeHidden();
    const readStatus = () => page.evaluate((id) => (
      JSON.parse(localStorage.getItem('background-task-store') ?? '{}').state?.tasks[id]?.status
    ), taskId);
    await expect.poll(readStatus).toBe('cancelled');
    const beforeRelease = api.counts().statusRequests;
    api.releaseStatusResponse();
    await page.waitForTimeout(2200);
    expect(api.counts().statusRequests).toBe(beforeRelease);
    expect(await readStatus()).toBe('cancelled');
    await expect(progress).toBeHidden();
  });

  test('ignores an active-task restore response after the page becomes stale', async ({ page }) => {
    const projectId = 'batch-session-stale-restore-project';
    const api = await installBatchGenerationSessionMocks(page, projectId, {
      delayActiveTaskResponse: true,
    });

    await page.goto(`/project/${projectId}/chapters`);
    await api.waitForActiveTaskRequest();
    await page.goto('/projects');
    api.releaseActiveTaskResponse();
    await page.waitForTimeout(300);

    expect(api.counts().statusRequests).toBe(0);
  });

  test('does not overlap slow polling requests and stops the session on unmount', async ({ page }) => {
    const projectId = 'batch-session-slow-poll-project';
    const api = await installBatchGenerationSessionMocks(page, projectId, {
      delayStatusResponse: true,
    });

    await page.goto(`/project/${projectId}/chapters`);
    await api.waitForStatusRequest();
    await page.waitForTimeout(2300);
    expect(api.counts().statusRequests).toBe(1);

    await page.goto('/projects');
    api.releaseStatusResponse();
    await page.waitForTimeout(2300);
    expect(api.counts().statusRequests).toBe(1);
  });
});
