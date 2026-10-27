import { expect, test, type Page, type Route } from '@playwright/test';

const fulfillJson = async (route: Route, body: unknown) => {
  await route.fulfill({
    status: 200,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(body),
  });
};

const analysisTask = (
  chapterId: string,
  status: 'running' | 'completed' | 'none',
  progress: number,
) => ({
  has_task: status !== 'none',
  task_id: status === 'none' ? null : `analysis-${chapterId}`,
  chapter_id: chapterId,
  status,
  progress,
});

const chapterPayload = (chapterId: string, chapterNumber: number) => ({
  id: chapterId,
  project_id: 'project-1',
  chapter_number: chapterNumber,
  title: `测试章节${chapterNumber}`,
  content: `第${chapterNumber}章正文内容足够长，可以承载测试标注。`,
  word_count: 20,
});

const annotationsPayload = (chapterId: string, chapterNumber: number, total = 0) => ({
  chapter_id: chapterId,
  chapter_number: chapterNumber,
  title: `测试章节${chapterNumber}`,
  word_count: 20,
  annotations: total > 0 ? [{
    id: `${chapterId}-annotation-1`,
    type: 'hook',
    title: '测试钩子',
    content: '新同步的章节钩子',
    position: 1,
    length: 2,
    importance: 8,
    tags: [],
    metadata: {},
  }] : [],
  has_analysis: total > 0,
  summary: {
    total_annotations: total,
    hooks: total,
    foreshadows: 0,
    plot_points: 0,
    character_events: 0,
  },
});

const installPageShellMocks = async (page: Page) => {
  await page.addInitScript(() => {
    localStorage.clear();
    sessionStorage.clear();
    localStorage.setItem('announcement_hide_forever', 'true');
  });
  await page.route('**/api/**', async (route) => {
    await fulfillJson(route, {});
  });
  await page.route('**/api/auth/user', async (route) => {
    await fulfillJson(route, {
      id: 'chapter-reader-test-user',
      username: 'chapter-reader-test-user',
      is_admin: true,
    });
  });
  await page.route('**/api/projects', async (route) => {
    await fulfillJson(route, []);
  });
  await page.route('**/api/background-tasks?**', async (route) => {
    await fulfillJson(route, { total: 0, items: [] });
  });
  await page.route('**/api/chapters/batch-generate/active-tasks?**', async (route) => {
    await fulfillJson(route, { total: 0, items: [] });
  });
};

test.describe('chapter reader analysis polling', () => {
  test('serializes slow status requests and refreshes annotations at completion', async ({ page }) => {
    await installPageShellMocks(page);

    const pageErrors: string[] = [];
    page.on('pageerror', (error) => pageErrors.push(error.message));
    let statusRequests = 0;
    let activeStatusRequests = 0;
    let maxActiveStatusRequests = 0;
    let annotationRequests = 0;
    let analysisStarted = false;
    await page.route('**/api/chapters/chapter-1', async (route) => {
      await fulfillJson(route, chapterPayload('chapter-1', 1));
    });
    await page.route('**/api/chapters/chapter-1/navigation', async (route) => {
      await fulfillJson(route, {
        current: { id: 'chapter-1', chapter_number: 1, title: '测试章节1' },
        previous: null,
        next: null,
      });
    });
    await page.route('**/api/chapters/chapter-1/annotations', async (route) => {
      annotationRequests += 1;
      await fulfillJson(route, annotationsPayload('chapter-1', 1, annotationRequests > 1 ? 1 : 0));
    });
    await page.route('**/api/chapters/chapter-1/analysis/status', async (route) => {
      if (!analysisStarted) {
        await fulfillJson(route, analysisTask('chapter-1', 'none', 0));
        return;
      }
      statusRequests += 1;
      activeStatusRequests += 1;
      maxActiveStatusRequests = Math.max(maxActiveStatusRequests, activeStatusRequests);
      if (statusRequests === 1) {
        await new Promise((resolve) => setTimeout(resolve, 2300));
      }
      const completed = statusRequests >= 2;
      await fulfillJson(
        route,
        analysisTask('chapter-1', completed ? 'completed' : 'running', completed ? 100 : 35),
      );
      activeStatusRequests -= 1;
    });
    await page.route('**/api/chapters/chapter-1/analyze', async (route) => {
      analysisStarted = true;
      await fulfillJson(route, { task_id: 'analysis-chapter-1', status: 'pending' });
    });

    await page.goto('/chapters/chapter-1/reader');
    await expect(page.getByRole('heading', { name: '第1章 · 测试章节1' })).toBeVisible();
    await page.getByRole('button').filter({ hasText: '重新分析' }).click();
    await expect(page.getByText('正在分析章节...')).toBeVisible();
    await expect(page.getByText(/共有 1 个标注/)).toBeVisible();
    await expect(page.getByText('新同步的章节钩子')).toBeVisible();

    expect(maxActiveStatusRequests).toBe(1);
    expect(annotationRequests).toBe(2);
    expect(pageErrors).toEqual([]);
    const completedStatusRequests = statusRequests;
    expect(completedStatusRequests).toBeGreaterThanOrEqual(2);
    await page.waitForTimeout(2200);
    expect(statusRequests).toBe(completedStatusRequests);
  });

  test('ignores a completed response from the previous chapter after navigation', async ({ page }) => {
    await installPageShellMocks(page);

    let chapterOneStatusRequests = 0;
    let chapterOneAnnotationRequests = 0;
    let chapterOneAnalysisStarted = false;
    for (const [chapterId, chapterNumber] of [['chapter-1', 1], ['chapter-2', 2]] as const) {
      await page.route(`**/api/chapters/${chapterId}`, async (route) => {
        await fulfillJson(route, chapterPayload(chapterId, chapterNumber));
      });
      await page.route(`**/api/chapters/${chapterId}/annotations`, async (route) => {
        if (chapterId === 'chapter-1') chapterOneAnnotationRequests += 1;
        await fulfillJson(route, annotationsPayload(chapterId, chapterNumber));
      });
    }
    await page.route('**/api/chapters/chapter-1/navigation', async (route) => {
      await fulfillJson(route, {
        current: { id: 'chapter-1', chapter_number: 1, title: '测试章节1' },
        previous: null,
        next: { id: 'chapter-2', chapter_number: 2, title: '测试章节2' },
      });
    });
    await page.route('**/api/chapters/chapter-2/navigation', async (route) => {
      await fulfillJson(route, {
        current: { id: 'chapter-2', chapter_number: 2, title: '测试章节2' },
        previous: { id: 'chapter-1', chapter_number: 1, title: '测试章节1' },
        next: null,
      });
    });
    await page.route('**/api/chapters/chapter-1/analysis/status', async (route) => {
      if (!chapterOneAnalysisStarted) {
        await fulfillJson(route, analysisTask('chapter-1', 'none', 0));
        return;
      }
      chapterOneStatusRequests += 1;
      if (chapterOneStatusRequests === 1) {
        await new Promise((resolve) => setTimeout(resolve, 2300));
        await fulfillJson(route, analysisTask('chapter-1', 'completed', 100));
        return;
      }
      await fulfillJson(route, analysisTask('chapter-1', 'running', 25));
    });
    await page.route('**/api/chapters/chapter-1/analyze', async (route) => {
      chapterOneAnalysisStarted = true;
      await fulfillJson(route, { task_id: 'analysis-chapter-1', status: 'pending' });
    });
    await page.route('**/api/chapters/chapter-2/analysis/status', async (route) => {
      await fulfillJson(route, analysisTask('chapter-2', 'none', 0));
    });

    await page.goto('/chapters/chapter-1/reader');
    await expect(page.getByRole('heading', { name: '第1章 · 测试章节1' })).toBeVisible();
    await page.getByRole('button').filter({ hasText: '重新分析' }).click();
    await expect.poll(() => chapterOneStatusRequests).toBe(1);
    await page.locator('button[title="下一章: 测试章节2"]').click();
    await expect(page.getByRole('heading', { name: '第2章 · 测试章节2' })).toBeVisible();
    await expect(page.getByRole('button', { name: '重新分析' })).toBeEnabled();

    await page.waitForTimeout(2600);
    await expect(page.getByRole('heading', { name: '第2章 · 测试章节2' })).toBeVisible();
    await expect(page.getByText('正在分析章节...')).toHaveCount(0);
    expect(chapterOneAnnotationRequests).toBe(1);
  });
});
