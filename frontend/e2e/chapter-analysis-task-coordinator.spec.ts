import { expect, test, type Page } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  fulfillJson,
  installCompletedTaskProjectShellMocks,
} from './helpers/completedTaskPageMocks';

const buildAnalysisTask = (status: 'running' | 'completed') => ({
  chapter_id: 'chapter-1',
  has_task: true,
  task_id: 'analysis-task-1',
  status,
  progress: status === 'completed' ? 100 : 50,
  message: status,
  error_code: null,
  error_message: null,
});

const installChapterAnalysisCoordinatorMocks = async (
  page: Page,
  projectId: string,
  options: { delayFirstAnalysisResponse?: boolean } = {},
) => {
  let activeAnalysisRequests = 0;
  let analysisRequests = 0;
  let maxActiveAnalysisRequests = 0;
  let releaseFirstAnalysisResponse: (() => void) | undefined;
  let markFirstAnalysisRequestStarted: (() => void) | undefined;
  const firstAnalysisResponseReleased = new Promise<void>((resolve) => {
    releaseFirstAnalysisResponse = resolve;
  });
  const firstAnalysisRequestStarted = new Promise<void>((resolve) => {
    markFirstAnalysisRequestStarted = resolve;
  });

  await page.addInitScript(() => {
    localStorage.clear();
    sessionStorage.clear();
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
  await page.route(`**/api/chapters/project/${projectId}/batch-generate/active`, async (route) => {
    await fulfillJson(route, { has_active_task: false, task: null });
  });
  await page.route('**/api/chapters/analysis/status/batch', async (route) => {
    analysisRequests += 1;
    activeAnalysisRequests += 1;
    maxActiveAnalysisRequests = Math.max(maxActiveAnalysisRequests, activeAnalysisRequests);
    if (analysisRequests === 1) {
      markFirstAnalysisRequestStarted?.();
      if (options.delayFirstAnalysisResponse) {
        await firstAnalysisResponseReleased;
      }
    }

    const task = buildAnalysisTask(analysisRequests === 1 ? 'running' : 'completed');
    await fulfillJson(route, { items: { 'chapter-1': task } });
    activeAnalysisRequests -= 1;
  });

  return {
    counts: () => ({ analysisRequests, maxActiveAnalysisRequests }),
    releaseFirstAnalysisResponse: () => releaseFirstAnalysisResponse?.(),
    waitForFirstAnalysisRequest: () => firstAnalysisRequestStarted,
  };
};

test.describe('chapter analysis task coordinator', () => {
  test('keeps serial polling infrastructure outside the React hook', async () => {
    const source = await readFile(
      new URL('../src/features/chapters/hooks/useChapterAnalysisTaskCoordinator.ts', import.meta.url),
      'utf8',
    );

    expect(source).toContain("from '../../../utils/serialPolling'");
    expect(source).not.toMatch(/(?:window\.)?(?:setInterval|clearInterval)\s*\(/);
    expect(source).not.toContain('pollingRequestTokenRef');
  });

  test('stops polling after the tracked analysis task reaches a terminal state', async ({ page }) => {
    const projectId = 'chapter-analysis-polling-project';
    const api = await installChapterAnalysisCoordinatorMocks(page, projectId);

    await page.goto(`/project/${projectId}/chapters`);
    await expect(page.getByRole('button', { name: /批量生成/ }).first()).toBeVisible();
    await expect.poll(() => api.counts().analysisRequests).toBeGreaterThanOrEqual(2);

    await page.waitForTimeout(250);
    const requestsAfterCompletion = api.counts().analysisRequests;
    await page.waitForTimeout(2300);
    expect(api.counts().analysisRequests).toBe(requestsAfterCompletion);
  });

  test('ignores a delayed analysis response after the chapter page unmounts', async ({ page }) => {
    const projectId = 'chapter-analysis-stale-project';
    const api = await installChapterAnalysisCoordinatorMocks(page, projectId, {
      delayFirstAnalysisResponse: true,
    });

    await page.goto(`/project/${projectId}/chapters`);
    await api.waitForFirstAnalysisRequest();
    await page.goto('/projects');
    api.releaseFirstAnalysisResponse();
    await page.waitForTimeout(2300);

    expect(api.counts().analysisRequests).toBe(1);
  });

  test('does not overlap a slow chapter analysis polling request', async ({ page }) => {
    const projectId = 'chapter-analysis-single-flight-project';
    const api = await installChapterAnalysisCoordinatorMocks(page, projectId, {
      delayFirstAnalysisResponse: true,
    });

    await page.goto(`/project/${projectId}/chapters`);
    await api.waitForFirstAnalysisRequest();
    await page.waitForTimeout(2300);
    expect(api.counts().analysisRequests).toBe(1);
    expect(api.counts().maxActiveAnalysisRequests).toBe(1);

    api.releaseFirstAnalysisResponse();
    await expect.poll(() => api.counts().analysisRequests).toBeGreaterThanOrEqual(2);
    expect(api.counts().maxActiveAnalysisRequests).toBe(1);
  });
});
