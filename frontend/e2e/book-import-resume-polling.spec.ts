import { expect, test, type Page, type Route } from '@playwright/test';

const taskId = 'book-import-resume-task';

const fulfillJson = async (route: Route, body: unknown) => {
  await route.fulfill({
    status: 200,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(body),
  });
};

const installPageShellMocks = async (page: Page) => {
  await page.route('**/api/**', async (route) => {
    await fulfillJson(route, {});
  });
  await page.route('**/api/auth/user', async (route) => {
    await fulfillJson(route, {
      id: 'book-import-test-user',
      username: 'book-import-test-user',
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

test.describe('book import resume polling', () => {
  test('keeps one status request active and reaches preview after restoring a running task', async ({ page }) => {
    const pageErrors: string[] = [];
    const consoleErrors: string[] = [];
    page.on('pageerror', (error) => pageErrors.push(error.message));
    page.on('console', (entry) => {
      if (entry.type() === 'error' && !entry.text().startsWith('Warning:')) {
        consoleErrors.push(entry.text());
      }
    });
    await page.addInitScript(({ restoredTaskId, cachedAt }) => {
      localStorage.clear();
      sessionStorage.clear();
      localStorage.setItem('announcement_hide_forever', 'true');
      sessionStorage.setItem('book_import_page_cache_v1', JSON.stringify({
        taskId: restoredTaskId,
        taskStatus: {
          task_id: restoredTaskId,
          status: 'running',
          progress: 20,
          message: '恢复中的解析任务',
          created_at: '2026-08-14T00:00:00Z',
          updated_at: '2026-08-14T00:00:01Z',
        },
        preview: null,
        applyProgress: 0,
        applyMessage: '',
        applyError: null,
        isApplyComplete: false,
        failedSteps: [],
        retrying: false,
        retryProgress: 0,
        retryMessage: '',
        importedProjectId: null,
        cachedAt,
      }));
    }, { restoredTaskId: taskId, cachedAt: Date.now() });
    await installPageShellMocks(page);

    let statusRequests = 0;
    let activeStatusRequests = 0;
    let maxActiveStatusRequests = 0;
    let previewRequests = 0;
    await page.route(`**/api/book-import/tasks/${taskId}`, async (route) => {
      statusRequests += 1;
      activeStatusRequests += 1;
      maxActiveStatusRequests = Math.max(maxActiveStatusRequests, activeStatusRequests);
      if (statusRequests === 1) {
        await new Promise((resolve) => setTimeout(resolve, 1800));
      }

      const completed = statusRequests >= 3;
      await fulfillJson(route, {
        task_id: taskId,
        status: completed ? 'completed' : 'running',
        progress: completed ? 100 : 40 + statusRequests * 10,
        message: completed ? '解析完成' : `解析轮次 ${statusRequests}`,
        created_at: '2026-08-14T00:00:00Z',
        updated_at: `2026-08-14T00:00:0${statusRequests + 1}Z`,
      });
      activeStatusRequests -= 1;
    });
    await page.route(`**/api/book-import/tasks/${taskId}/preview`, async (route) => {
      previewRequests += 1;
      await fulfillJson(route, {
        task_id: taskId,
        project_suggestion: {
          title: '恢复后的拆书项目',
          narrative_perspective: '第三人称',
          target_words: 10000,
        },
        chapters: [{
          title: '恢复后的章节',
          content: '章节内容',
          chapter_number: 1,
        }],
        outlines: [],
        warnings: [],
      });
    });

    await page.goto('/projects?view=book-import');
    await expect(page.getByText('已恢复上次的导入进度')).toBeVisible();
    await expect.poll(() => statusRequests, { timeout: 12_000 }).toBe(3);
    await expect.poll(() => previewRequests, { timeout: 5_000 }).toBe(1);
    expect(pageErrors).toEqual([]);
    expect(consoleErrors).toEqual([]);
    await expect(page.getByText('预览章节').locator('..').getByText('1')).toBeVisible();
    await expect(page.getByText('第1章 · 恢复后的章节')).toBeVisible();

    expect(maxActiveStatusRequests).toBe(1);
    await page.waitForTimeout(1800);
    expect(statusRequests).toBe(3);
  });
});
