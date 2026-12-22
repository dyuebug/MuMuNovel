import { expect, test, type Page } from '@playwright/test';

import {
  fulfillJson,
  installCompletedTaskProjectShellMocks,
  seedCompletedTask,
} from './helpers/completedTaskPageMocks';

const installChapterPageMocks = async (
  page: Page,
  projectId: string,
  options: {
    delayFirstBatchAnalysisRequest?: boolean;
    delaySecondChapterRequest?: boolean;
    failFirstSingleAnalysisRequest?: boolean;
    failSecondChapterRequest?: boolean;
    singleAnalysisCompleted?: boolean;
  } = {},
) => {
  let batchAnalysisRequests = 0;
  let chapterRequests = 0;
  let singleAnalysisRequests = 0;
  let releaseDelayedBatchAnalysisRequest: (() => void) | undefined;
  let releaseDelayedChapterRequest: (() => void) | undefined;
  let resolveDelayedBatchAnalysisRequestStarted: (() => void) | undefined;
  let resolveDelayedChapterRequestStarted: (() => void) | undefined;
  const delayedBatchAnalysisRequest = new Promise<void>((resolve) => {
    releaseDelayedBatchAnalysisRequest = resolve;
  });
  const delayedBatchAnalysisRequestStarted = new Promise<void>((resolve) => {
    resolveDelayedBatchAnalysisRequestStarted = resolve;
  });
  const delayedChapterRequest = new Promise<void>((resolve) => {
    releaseDelayedChapterRequest = resolve;
  });
  const delayedChapterRequestStarted = new Promise<void>((resolve) => {
    resolveDelayedChapterRequestStarted = resolve;
  });

  await page.route((url) => url.pathname === `/api/chapters/project/${projectId}`, async (route) => {
    chapterRequests += 1;
    if (options.delaySecondChapterRequest && chapterRequests === 2) {
      resolveDelayedChapterRequestStarted?.();
      await delayedChapterRequest;
    }
    if (options.failSecondChapterRequest && chapterRequests === 2) {
      await fulfillJson(route, { detail: 'temporary chapter refresh failure' }, 503);
      return;
    }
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
  await page.route(`**/api/chapters/project/${projectId}/batch-generate/active`, async (route) => {
    await fulfillJson(route, { has_active_task: false, task: null });
  });
  await page.route('**/api/chapters/analysis/status/batch', async (route) => {
    batchAnalysisRequests += 1;
    if (options.delayFirstBatchAnalysisRequest && batchAnalysisRequests === 1) {
      resolveDelayedBatchAnalysisRequestStarted?.();
      await delayedBatchAnalysisRequest;
    }
    await fulfillJson(route, {
      items: options.delayFirstBatchAnalysisRequest
        ? {
            'chapter-1': {
              chapter_id: 'chapter-1',
              has_task: true,
              task_id: 'stale-analysis-task',
              status: 'running',
              progress: 50,
              error_code: null,
              error_message: null,
            },
          }
        : {},
    });
  });
  await page.route('**/api/chapters/chapter-1/analysis/status', async (route) => {
    singleAnalysisRequests += 1;
    if (options.failFirstSingleAnalysisRequest && singleAnalysisRequests === 1) {
      await fulfillJson(route, { detail: 'temporary analysis refresh failure' }, 503);
      return;
    }
    await fulfillJson(route, options.singleAnalysisCompleted
      ? {
          chapter_id: 'chapter-1',
          has_task: true,
          task_id: 'current-analysis-task',
          status: 'completed',
          progress: 100,
          error_code: null,
          error_message: null,
        }
      : {
          chapter_id: 'chapter-1',
          has_task: false,
          task_id: null,
          status: 'none',
          progress: 0,
          error_code: null,
          error_message: null,
        });
  });

  return {
    counts: () => ({ batchAnalysisRequests, chapterRequests, singleAnalysisRequests }),
    releaseDelayedBatchAnalysisRequest: () => releaseDelayedBatchAnalysisRequest?.(),
    releaseDelayedChapterRequest: () => releaseDelayedChapterRequest?.(),
    waitForDelayedBatchAnalysisRequest: () => delayedBatchAnalysisRequestStarted,
    waitForDelayedChapterRequest: () => delayedChapterRequestStarted,
  };
};

test('runs both refresh phases for a completed batch chapter task', async ({ page }) => {
  const projectId = 'chapter-batch-refresh-project';
  const taskId = 'chapter-batch-refresh-task';
  const markerKey = `background-task-refresh:chapters-batch:${taskId}`;
  await seedCompletedTask(page, { projectId, taskId, taskType: 'chapters_batch_generate' });
  const shellApi = await installCompletedTaskProjectShellMocks(page, projectId);
  const chapterApi = await installChapterPageMocks(page, projectId);

  await page.goto(`/project/${projectId}/chapters`);
  await expect(page.getByRole('button', { name: /批量生成/ }).first()).toBeVisible();
  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey))
    .toBe('1');

  expect(chapterApi.counts().chapterRequests).toBeGreaterThanOrEqual(1);
  expect(shellApi.counts().projectRequests).toBeGreaterThanOrEqual(2);
});

test('uses the completed single task checkpoint to refresh chapter analysis', async ({ page }) => {
  const projectId = 'chapter-single-refresh-project';
  const taskId = 'chapter-single-refresh-task';
  const markerKey = `background-task-refresh:chapters-single:${taskId}`;
  await seedCompletedTask(page, {
    projectId,
    taskId,
    taskType: 'chapter_single_generate',
    checkpoint: { chapter_id: 'chapter-1' },
  });
  const shellApi = await installCompletedTaskProjectShellMocks(page, projectId);
  const chapterApi = await installChapterPageMocks(page, projectId);

  await page.goto(`/project/${projectId}/chapters`);
  await expect(page.getByRole('button', { name: /批量生成/ }).first()).toBeVisible();
  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey))
    .toBe('1');

  expect(chapterApi.counts().singleAnalysisRequests).toBeGreaterThanOrEqual(1);
  expect(shellApi.counts().projectRequests).toBeGreaterThanOrEqual(2);
});

test('does not let an older batch analysis response overwrite a newer single refresh', async ({ page }) => {
  const projectId = 'chapter-single-analysis-race-project';
  const taskId = 'chapter-single-analysis-race-task';
  const markerKey = `background-task-refresh:chapters-single:${taskId}`;
  await seedCompletedTask(page, {
    projectId,
    taskId,
    taskType: 'chapter_single_generate',
    checkpoint: { chapter_id: 'chapter-1' },
  });
  await installCompletedTaskProjectShellMocks(page, projectId);
  const chapterApi = await installChapterPageMocks(page, projectId, {
    delayFirstBatchAnalysisRequest: true,
    singleAnalysisCompleted: true,
  });

  await page.goto(`/project/${projectId}/chapters`);
  await chapterApi.waitForDelayedBatchAnalysisRequest();
  await expect.poll(() => chapterApi.counts().singleAnalysisRequests).toBeGreaterThanOrEqual(1);
  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey))
    .toBe('1');
  // The source entry can inspect the store directly; the production static
  // entry has no /src modules, so its request/refresh contract is asserted below.
  if (new URL(page.url()).port === '5175') {
    const taskStatus = await page.evaluate(async () => {
      const module = await import('/src/store/chapterAnalysisUi.ts');
      return module.useChapterAnalysisUiStore.getState().tasksMap['chapter-1']?.status;
    });
    expect(taskStatus).toBe('completed');
  }
  chapterApi.releaseDelayedBatchAnalysisRequest();

  await page.waitForTimeout(2300);
  expect(chapterApi.counts().batchAnalysisRequests).toBe(1);
  if (new URL(page.url()).port === '5175') {
    const taskStatus = await page.evaluate(async () => {
      const module = await import('/src/store/chapterAnalysisUi.ts');
      return module.useChapterAnalysisUiStore.getState().tasksMap['chapter-1']?.status;
    });
    expect(taskStatus).toBe('completed');
  }
});

test('retries the full batch refresh after the primary chapter request fails', async ({ page }) => {
  const projectId = 'chapter-batch-primary-retry-project';
  const taskId = 'chapter-batch-primary-retry-task';
  const markerKey = `background-task-refresh:chapters-batch:${taskId}`;
  await seedCompletedTask(page, { projectId, taskId, taskType: 'chapters_batch_generate' });
  await installCompletedTaskProjectShellMocks(page, projectId);
  const chapterApi = await installChapterPageMocks(page, projectId, {
    failSecondChapterRequest: true,
  });

  await page.goto(`/project/${projectId}/chapters`);
  await expect.poll(() => chapterApi.counts().chapterRequests).toBeGreaterThanOrEqual(2);
  expect(await page.evaluate((key) => sessionStorage.getItem(key), markerKey)).toBeNull();

  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey), {
    timeout: 7000,
  }).toBe('1');
  expect(chapterApi.counts().chapterRequests).toBeGreaterThanOrEqual(3);
});

test('retries both phases after the secondary single analysis request fails', async ({ page }) => {
  const projectId = 'chapter-single-secondary-retry-project';
  const taskId = 'chapter-single-secondary-retry-task';
  const markerKey = `background-task-refresh:chapters-single:${taskId}`;
  await seedCompletedTask(page, {
    projectId,
    taskId,
    taskType: 'chapter_single_generate',
    checkpoint: { chapter_id: 'chapter-1' },
  });
  await installCompletedTaskProjectShellMocks(page, projectId);
  const chapterApi = await installChapterPageMocks(page, projectId, {
    failFirstSingleAnalysisRequest: true,
  });

  await page.goto(`/project/${projectId}/chapters`);
  await expect.poll(() => chapterApi.counts().singleAnalysisRequests).toBeGreaterThanOrEqual(1);
  expect(await page.evaluate((key) => sessionStorage.getItem(key), markerKey)).toBeNull();

  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey), {
    timeout: 7000,
  }).toBe('1');
  expect(chapterApi.counts().singleAnalysisRequests).toBeGreaterThanOrEqual(2);
  expect(chapterApi.counts().chapterRequests).toBeGreaterThanOrEqual(3);
});

test('cancels a queued follow-up when the chapter page becomes stale', async ({ page }) => {
  const projectId = 'chapter-batch-stale-project';
  const taskId = 'chapter-batch-stale-task';
  const markerKey = `background-task-refresh:chapters-batch:${taskId}`;
  await seedCompletedTask(page, { projectId, taskId, taskType: 'chapters_batch_generate' });
  await installCompletedTaskProjectShellMocks(page, projectId);
  const chapterApi = await installChapterPageMocks(page, projectId, {
    delaySecondChapterRequest: true,
  });

  await page.goto(`/project/${projectId}/chapters`);
  await chapterApi.waitForDelayedChapterRequest();
  await page.goto('/projects');
  chapterApi.releaseDelayedChapterRequest();
  await page.waitForTimeout(100);

  expect(await page.evaluate((key) => sessionStorage.getItem(key), markerKey)).toBeNull();
});
