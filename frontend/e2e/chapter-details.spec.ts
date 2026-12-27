import { expect, test, type Page, type Route } from '@playwright/test';
import { fulfillJson, installCompletedTaskProjectShellMocks } from './helpers/completedTaskPageMocks';

const projectId = 'chapter-details-project';
const items = [1, 2].map((number) => ({
  id: 'chapter-' + number,
  project_id: projectId,
  chapter_number: number,
  title: 'Title ' + number,
  content_preview: 'Preview ' + number,
  has_content: true,
  word_count: 300,
  status: 'completed',
  created_at: '2026-08-12T00:00:00Z',
  updated_at: '2026-08-12T00:00:00Z',
}));

async function openChapters(
  page: Page,
  detail: (route: Route, index: number) => Promise<void>,
  expansionPlan?: string,
) {
  await page.addInitScript(() => localStorage.setItem('announcement_hide_forever', 'true'));
  await installCompletedTaskProjectShellMocks(page, projectId);
  const requests: string[] = [];
  await page.route('**/api/writing-styles/project/' + projectId, (route) => fulfillJson(route, {
    total: 1, styles: [{ id: 1, name: '测试文风', is_default: true }],
  }));
  await page.route('**/api/projects/' + projectId + '/novel-autopilot-runs*', (route) =>
    fulfillJson(route, { total: 0, items: [] }));
  await page.route((url) => url.pathname === '/api/chapters/project/' + projectId, async (route) => {
    expect(new URL(route.request().url()).searchParams.get('include_content')).toBe('false');
    await fulfillJson(route, {
      total: items.length,
      items: items.map((item) => ({ ...item, expansion_plan: expansionPlan })),
    });
  });
  await page.route('**/api/outlines/project/' + projectId, (route) => fulfillJson(route, { total: 0, items: [] }));
  await page.route('**/api/chapters/analysis/status/batch', (route) => fulfillJson(route, { items: {} }));
  await page.route(/\/api\/chapters\/chapter-[12]$/, async (route) => {
    const id = route.request().url().split('/').pop()!;
    requests.push(id);
    await detail(route, items.findIndex((item) => item.id === id));
  });
  await page.goto('/project/' + projectId + '/chapters');
  await expect(page.getByText('Preview 1', { exact: false }).first()).toBeVisible();
  expect(requests).toEqual([]);
  return requests;
}

const fullDetail = (route: Route, index: number) =>
  fulfillJson(route, { ...items[index], revision: 'base-revision', content: 'Complete text ' + (index + 1) });

test('keeps editor open without sending an unversioned body', async ({ page }) => {
  const requests = await openChapters(page, (route, index) =>
    fulfillJson(route, { ...items[index], content: 'Original' }));
  await page.getByRole('button', { name: /编\s*辑/ }).first().click();
  const body = page.locator('textarea[id$="content"]:visible');
  await body.fill('Local version');
  await page.getByRole('button', { name: '保存更改' }).click();
  await expect(page.getByText(/无法确认章节版本/)).toBeVisible();
  await expect(body).toHaveValue('Local version');
  expect(requests).toEqual(['chapter-1']);
});

test('fetches the complete chapter only when opening the editor', async ({ page }) => {
  const requests = await openChapters(page, fullDetail);
  const group = page.getByRole('button', { name: /Outline Workspace/ });
  await group.click();
  await expect(page.getByText('Preview 1')).toBeHidden();
  await group.click();
  await expect(page.getByText('Preview 1')).toBeVisible();
  await page.getByRole('button', { name: /编\s*辑/ }).first().click();
  await expect(page.locator('textarea[id$="content"]:visible')).toHaveValue('Complete text 1');
  expect(requests).toEqual(['chapter-1']);
});

test('fetches the complete chapter for reading', async ({ page }) => {
  const requests = await openChapters(page, fullDetail);
  await page.getByRole('button', { name: /阅\s*读/ }).first().click();
  await expect(page.getByText('Complete text 1')).toBeVisible();
  expect(requests).toEqual(['chapter-1']);
});

test('settings submit only writable fields and a late save leaves the next dialog open', async ({ page }) => {
  let release!: () => void;
  const pending = new Promise<void>((resolve) => { release = resolve; });
  const writes: unknown[] = [];
  await openChapters(page, async (route, index) => {
    expect(route.request().method()).toBe('PUT');
    writes.push(route.request().postDataJSON());
    await pending;
    await fullDetail(route, index);
  });
  const settings = page.getByRole('button', { name: /设\s*置/ });
  await settings.first().click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByRole('spinbutton')).not.toBeEditable();
  const title = dialog.getByRole('textbox');
  await title.fill('Updated');
  await title.press('Enter');
  await expect.poll(() => writes.length).toBe(1);
  await title.press('Enter');
  await dialog.getByRole('button', { name: /取\s*消/ }).click();
  await settings.nth(1).click();
  await expect(title).toHaveValue('Title 2');
  const refreshed = page.waitForResponse((res) => new URL(res.url()).pathname === '/api/chapters/project/' + projectId);
  release();
  await refreshed;
  await expect(title).toHaveValue('Title 2');
  expect(writes).toEqual([{ title: 'Updated', status: 'completed' }]);
});

test('a failed editor save keeps the draft available for retry', async ({ page }) => {
  let attempts = 0;
  await openChapters(page, async (route, index) => {
    if (route.request().method() === 'PUT') {
      attempts += 1;
      expect(route.request().postDataJSON().expected_revision).toBe('base-revision');
      expect(route.request().postDataJSON().content).toBe('Draft to retry');
      if (attempts === 1) return fulfillJson(route, { detail: 'Offline' }, 500);
    }
    await fullDetail(route, index);
  });
  await page.getByRole('button', { name: /编\s*辑/ }).first().click();
  const body = page.locator('textarea[id$="content"]:visible');
  await body.fill('Draft to retry');
  const save = page.getByRole('button', { name: '保存更改' });
  await save.click();
  await expect(page.getByText('Failed to update chapter.')).toBeVisible();
  await expect(body).toHaveValue('Draft to retry');
  await save.click();
  await expect(body).toHaveCount(0);
  expect(attempts).toBe(2);
});

test('never opens a blank editor on incomplete detail', async ({ page }) => {
  await openChapters(page, (route, index) => fulfillJson(route, items[index]));
  await page.getByRole('button', { name: /编\s*辑/ }).first().click();
  await expect(page.getByText('Failed to load chapter.')).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('saves a serialized plan and a separate summary while keeping generated metadata', async ({ page }) => {
  const plan = {
    outline_id: 'outline-a', plot_summary: 'A lost letter', key_events: ['Discovery'],
    character_focus: ['Lee'], emotional_tone: 'Quiet', narrative_goal: 'Find the author',
    conflict_type: 'Internal', estimated_words: 1200,
  };
  await page.route('**/api/characters/**', (route) => fulfillJson(route, { items: [], total: 0 }));
  await page.route('**/api/chapters/chapter-1/expansion-plan', (route) => fullDetail(route, 0));
  await openChapters(page, fullDetail, JSON.stringify(plan));
  await page.getByTitle('编辑章节规划').first().click();
  const dialog = page.getByRole('dialog');
  await dialog.locator('textarea[id$="summary"]').fill('New summary');
  const request = page.waitForRequest('**/api/chapters/chapter-1/expansion-plan');
  await dialog.getByRole('button', { name: /保\s*存/ }).click();
  const submitted = await request;
  expect(submitted.method()).toBe('PUT');
  const payload = submitted.postDataJSON();
  expect(payload.summary).toBe('New summary');
  expect(JSON.parse(payload.plan)).toMatchObject(plan);
  expect(JSON.parse(payload.plan)).not.toHaveProperty('summary');
  await expect(dialog).toHaveCount(0);
});

test('does not replace a malformed plan with an empty form', async ({ page }) => {
  await openChapters(page, fullDetail, '{"key_events":');
  await page.getByTitle('编辑章节规划').first().click();
  await expect(page.getByText('Invalid chapter plan. The original plan was preserved.')).toBeVisible();
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

test('an older response cannot replace the chapter selected later', async ({ page }) => {
  let release!: () => void;
  let finish!: () => void;
  const finished = new Promise<void>((resolve) => { finish = resolve; });
  const pending = new Promise<void>((resolve) => { release = resolve; });
  const requests = await openChapters(page, async (route, index) => {
    if (index === 0) await pending;
    await fullDetail(route, index);
    if (index === 0) finish();
  });
  const read = page.getByRole('button', { name: /阅\s*读/ });
  await read.first().click();
  await expect.poll(() => requests.length).toBe(1);
  await read.nth(1).click();
  await expect(page.getByText('Complete text 2')).toBeVisible();
  release();
  await finished;
  await expect(page.getByText('Complete text 1')).toHaveCount(0);
  await expect(page.getByText('Complete text 2')).toBeVisible();
});

test('saves with the revision returned alongside generated chapter content', async ({ page }) => {
  let generated = false;
  const writes: unknown[] = [];
  await openChapters(page, async (route, index) => {
    if (route.request().method() === 'PUT') {
      writes.push(route.request().postDataJSON());
      await fulfillJson(route, { ...items[index], revision: 'v3', content: '生成后编辑' });
    } else if (generated) {
      await fulfillJson(route, { ...items[index], revision: 'v2', content: '生成正文' });
    } else {
      await fullDetail(route, index);
    }
  });
  await page.route('**/api/chapters/chapter-1/generate-background', (route) => fulfillJson(route, {
    task_id: 'generation-1', chapter_id: 'chapter-1', status: 'pending', message: '已创建',
  }));
  await page.route('**/api/chapters/batch-generate/generation-1/stream', (route) =>
    route.fulfill({ contentType: 'text/event-stream', body: 'data: {"type":"done"}\n\n' }));
  await page.route('**/api/chapters/batch-generate/generation-1/status', async (route) => {
    generated = true;
    await fulfillJson(route, { batch_id: 'generation-1', status: 'completed', total: 1, completed: 1 });
  });
  await page.getByRole('button', { name: /编\s*辑/ }).first().click();
  const body = page.locator('textarea[id$="content"]:visible');
  await expect(body).toHaveValue('Complete text 1');
  await expect(page.getByText('测试文风（默认）').first()).toBeVisible();
  await page.getByTitle('继续生成章节内容').click();
  await page.getByRole('dialog').filter({ hasText: '确认继续生成' })
    .getByRole('button', { name: '继续生成' }).click();
  await expect(body).toHaveValue('生成正文', { timeout: 12000 });
  await body.fill('生成后编辑');
  await page.getByRole('button', { name: '保存更改' }).click();
  await expect.poll(() => writes).toMatchObject([{ expected_revision: 'v2', content: '生成后编辑' }]);
});

for (const outcome of ['no revision', 'conflict', 'saved'] as const) {
  test('comparison applies the displayed revision only - ' + outcome, async ({ page }) => {
    const writes: unknown[] = [];
    await installCompletedTaskProjectShellMocks(page, projectId);
    await page.route('**/api/chapters/comparison-1', async route => {
      expect(route.request().method()).toBe('PUT');
      writes.push(route.request().postDataJSON());
      await route.fulfill({ status: outcome === 'conflict' ? 409 : 200, json: {} });
    });
    await page.goto('/');
    await page.evaluate(async revision => {
      const path = '/e2e/fixtures/chapterComparison.tsx';
      const fixture = await import(path);
      fixture.mountComparison(revision);
    }, outcome === 'no revision' ? undefined : 'original-revision');
    const apply = page.getByRole('button', { name: '确认采纳测试正文' });
    await apply.click();
    if (outcome === 'saved') {
      await expect(apply).toHaveCount(0);
    } else {
      await expect(page.getByText(outcome === 'conflict'
        ? '章节已被修改，请重新加载后再比较。'
        : '保存正文前需要读取章节版本。')).toBeVisible();
      await expect(apply).toBeEnabled();
      await expect(page.getByText('待采纳正文', { exact: false }).first()).toBeVisible();
    }
    expect(writes).toEqual(outcome === 'no revision' ? [] : [
      { content: '待采纳正文', expected_revision: 'original-revision' },
    ]);
  });
}
