import { expect, test, type Page } from '@playwright/test';

import {
  fulfillJson,
  installCompletedTaskProjectShellMocks,
  seedCompletedTask,
} from './helpers/completedTaskPageMocks';

const chapterPayload = (projectId: string) => ({
  id: 'chapter-1',
  project_id: projectId,
  chapter_number: 1,
  title: '自动刷新章节',
  content: '这是用于验证自动刷新生命周期的章节正文。',
  summary: '自动刷新测试',
  status: 'completed',
  word_count: 20,
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:00Z',
});

const annotationsPayload = (projectId: string) => ({
  chapter_id: 'chapter-1',
  project_id: projectId,
  chapter_number: 1,
  title: '自动刷新章节',
  word_count: 20,
  annotations: [],
  has_analysis: false,
  summary: {
    total_annotations: 1,
    hooks: 1,
    foreshadows: 0,
    plot_points: 0,
    character_events: 0,
  },
});

const installChapterAnalysisMocks = async (
  page: Page,
  projectId: string,
  options: { failSecondAnnotationsRequest?: boolean } = {},
) => {
  let chapterRequests = 0;
  let annotationsRequests = 0;
  let navigationRequests = 0;
  let trendRequests = 0;

  await page.route((url) => url.pathname === `/api/chapters/project/${projectId}`, async (route) => {
    chapterRequests += 1;
    await fulfillJson(route, {
      total: 1,
      items: [chapterPayload(projectId)],
    });
  });
  await page.route(`**/api/chapters/project/${projectId}/quality-trend**`, async (route) => {
    trendRequests += 1;
    await fulfillJson(route, { project_id: projectId, items: [] });
  });
  await page.route('**/api/chapters/chapter-1', async (route) => {
    await fulfillJson(route, chapterPayload(projectId));
  });
  await page.route('**/api/chapters/chapter-1/annotations', async (route) => {
    annotationsRequests += 1;
    if (options.failSecondAnnotationsRequest && annotationsRequests === 2) {
      await fulfillJson(route, { detail: 'temporary annotation refresh failure' }, 503);
      return;
    }
    await fulfillJson(route, annotationsPayload(projectId));
  });
  await page.route('**/api/chapters/chapter-1/navigation', async (route) => {
    navigationRequests += 1;
    await fulfillJson(route, {
      current: { id: 'chapter-1', chapter_number: 1, title: '自动刷新章节' },
      previous: null,
      next: null,
    });
  });
  await page.route('**/api/chapters/chapter-1/analysis', async (route) => {
    await fulfillJson(route, { detail: 'Chapter analysis not found' }, 404);
  });

  return {
    counts: () => ({
      chapterRequests,
      annotationsRequests,
      navigationRequests,
      trendRequests,
    }),
  };
};

test('keeps chapter metadata responses inside the chapter load owner', async ({ page }) => {
  const projectId = 'chapter-analysis-owner-project';
  const taskId = 'chapter-analysis-owner-task';
  const markerKey = `background-task-refresh:chapter-analysis-autopilot:${taskId}`;
  await seedCompletedTask(page, {
    projectId,
    taskId,
    taskType: 'novel_book_autopilot',
  });
  await installCompletedTaskProjectShellMocks(page, projectId);
  const api = await installChapterAnalysisMocks(page, projectId);

  await page.goto(`/project/${projectId}/chapter-analysis`);
  const annotationMetric = page.getByText('标注总数').locator('..');
  await expect(annotationMetric.getByText('1', { exact: true })).toBeVisible();
  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey))
    .toBe('1');

  expect(api.counts().annotationsRequests).toBeGreaterThanOrEqual(2);
  expect(api.counts().navigationRequests).toBeGreaterThanOrEqual(2);
  expect(api.counts().trendRequests).toBeGreaterThanOrEqual(2);
});

test('does not handle an autopilot refresh until required chapter metadata succeeds', async ({ page }) => {
  const projectId = 'chapter-analysis-retry-project';
  const taskId = 'chapter-analysis-retry-task';
  const markerKey = `background-task-refresh:chapter-analysis-autopilot:${taskId}`;
  await seedCompletedTask(page, {
    projectId,
    taskId,
    taskType: 'novel_book_autopilot',
  });
  await installCompletedTaskProjectShellMocks(page, projectId);
  const api = await installChapterAnalysisMocks(page, projectId, {
    failSecondAnnotationsRequest: true,
  });

  await page.goto(`/project/${projectId}/chapter-analysis`);
  const annotationMetric = page.getByText('标注总数').locator('..');
  await expect(annotationMetric.getByText('1', { exact: true })).toBeVisible();
  await expect.poll(() => api.counts().annotationsRequests).toBeGreaterThanOrEqual(2);
  expect(await page.evaluate((key) => sessionStorage.getItem(key), markerKey)).toBeNull();

  await expect.poll(() => page.evaluate((key) => sessionStorage.getItem(key), markerKey), {
    timeout: 7000,
  }).toBe('1');
  expect(api.counts().annotationsRequests).toBeGreaterThanOrEqual(3);
});
