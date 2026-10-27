import { expect, test, type Page, type Route } from '@playwright/test';

import type { PromptWorkshopItem } from '../src/types';

interface WorkshopItemState {
  id: string;
  name: string;
  isLiked: boolean;
  likeCount: number;
  downloadCount: number;
}

const projectId = 'prompt-workshop-request-ownership-project';

const fulfillJson = async (route: Route, body: unknown, status = 200) => {
  await route.fulfill({
    status,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(body),
  });
};

const buildWorkshopItem = (item: WorkshopItemState): PromptWorkshopItem => ({
  id: item.id,
  name: item.name,
  description: `${item.name} description`,
  prompt_content: `${item.name} content`,
  category: 'fantasy',
  tags: ['test'],
  author_name: 'E2E author',
  is_official: false,
  download_count: item.downloadCount,
  like_count: item.likeCount,
  is_liked: item.isLiked,
  created_at: '2026-08-14T00:00:00Z',
});

const installPromptWorkshopMocks = async (page: Page) => {
  const items = new Map<string, WorkshopItemState>([
    ['item-a', {
      id: 'item-a',
      name: '提示词 A',
      isLiked: false,
      likeCount: 0,
      downloadCount: 0,
    }],
    ['item-b', {
      id: 'item-b',
      name: '提示词 B',
      isLiked: false,
      likeCount: 0,
      downloadCount: 0,
    }],
  ]);

  let delayNextList = false;
  let failNextList = false;
  let resolveDelayedListStarted: (() => void) | undefined;
  const delayedListStarted = new Promise<void>((resolve) => {
    resolveDelayedListStarted = resolve;
  });
  let releaseDelayedList: (() => void) | undefined;
  const delayedListRelease = new Promise<void>((resolve) => {
    releaseDelayedList = resolve;
  });

  let resolveLikeAStarted: (() => void) | undefined;
  const likeAStarted = new Promise<void>((resolve) => {
    resolveLikeAStarted = resolve;
  });
  let releaseLikeA: (() => void) | undefined;
  const likeARelease = new Promise<void>((resolve) => {
    releaseLikeA = resolve;
  });

  const importStarted = new Map<string, Promise<void>>();
  const resolveImportStarted = new Map<string, () => void>();
  const importRelease = new Map<string, Promise<void>>();
  const resolveImportRelease = new Map<string, () => void>();
  for (const itemId of items.keys()) {
    importStarted.set(itemId, new Promise<void>((resolve) => {
      resolveImportStarted.set(itemId, resolve);
    }));
    importRelease.set(itemId, new Promise<void>((resolve) => {
      resolveImportRelease.set(itemId, resolve);
    }));
  }

  await page.route('**/api/**', async (route) => {
    await fulfillJson(route, {});
  });
  await page.route('**/api/auth/user', async (route) => {
    await fulfillJson(route, {
      id: 'prompt-workshop-e2e-user',
      username: 'prompt-workshop-e2e-user',
      is_admin: false,
    });
  });
  await page.route('**/api/background-tasks**', async (route) => {
    await fulfillJson(route, { total: 0, items: [] });
  });
  await page.route(`**/api/projects/${projectId}/workflow-state`, async (route) => {
    await fulfillJson(route, {
      schema_version: 1,
      project_id: projectId,
      phase: 'writing',
      allowed_transitions: [],
      can_rollback: true,
      suggested_next_phase: null,
      updated_at: '2026-08-14T00:00:00Z',
      source: 'projects.status',
    });
  });
  await page.route(`**/api/projects/${projectId}`, async (route) => {
    await fulfillJson(route, {
      id: projectId,
      title: 'Prompt Workshop E2E',
      description: 'Prompt Workshop request ownership test project',
      theme: 'request ownership',
      genre: 'fantasy',
      target_words: 100000,
      current_words: 0,
      status: 'writing',
      wizard_status: 'completed',
      wizard_step: 4,
      created_at: '2026-08-14T00:00:00Z',
      updated_at: '2026-08-14T00:00:00Z',
    });
  });
  await page.route(/\/api\/prompt-workshop\/status(?:\?.*)?$/, async (route) => {
    await fulfillJson(route, {
      mode: 'client',
      instance_id: 'prompt-workshop-e2e-instance',
      cloud_connected: false,
    });
  });
  await page.route(/\/api\/prompt-workshop\/items(?:\?.*)?$/, async (route) => {
    const snapshot = [...items.values()].map(buildWorkshopItem);
    if (failNextList) {
      failNextList = false;
      await fulfillJson(route, { detail: 'temporary list refresh failure' }, 503);
      return;
    }
    if (delayNextList) {
      delayNextList = false;
      resolveDelayedListStarted?.();
      await delayedListRelease;
    }
    await fulfillJson(route, {
      success: true,
      data: {
        total: snapshot.length,
        page: 1,
        limit: 12,
        items: snapshot,
        categories: [],
      },
    });
  });
  await page.route(/\/api\/prompt-workshop\/items\/(item-a|item-b)\/like(?:\?.*)?$/, async (route) => {
    const itemId = new URL(route.request().url()).pathname.split('/').at(-2) ?? '';
    if (itemId === 'item-a') {
      resolveLikeAStarted?.();
      await likeARelease;
    }
    const item = items.get(itemId);
    if (!item) {
      await fulfillJson(route, { detail: 'item not found' }, 404);
      return;
    }
    item.isLiked = !item.isLiked;
    item.likeCount += item.isLiked ? 1 : -1;
    await fulfillJson(route, {
      success: true,
      liked: item.isLiked,
      like_count: item.likeCount,
    });
  });
  await page.route(/\/api\/prompt-workshop\/items\/(item-a|item-b)\/import(?:\?.*)?$/, async (route) => {
    const itemId = new URL(route.request().url()).pathname.split('/').at(-2) ?? '';
    resolveImportStarted.get(itemId)?.();
    await importRelease.get(itemId);
    const item = items.get(itemId);
    if (!item) {
      await fulfillJson(route, { detail: 'item not found' }, 404);
      return;
    }
    item.downloadCount += 1;
    await fulfillJson(route, {
      success: true,
      message: 'imported',
      writing_style: {},
    });
  });

  return {
    armDelayedList: () => {
      delayNextList = true;
    },
    failNextListRefresh: () => {
      failNextList = true;
    },
    releaseDelayedList: () => releaseDelayedList?.(),
    releaseImport: (itemId: string) => resolveImportRelease.get(itemId)?.(),
    releaseLikeA: () => releaseLikeA?.(),
    waitForDelayedListStart: () => delayedListStarted,
    waitForImportStart: (itemId: string) => importStarted.get(itemId) ?? Promise.resolve(),
    waitForLikeAStart: () => likeAStarted,
  };
};

const openPromptWorkshop = async (page: Page) => {
  const pageErrors: string[] = [];
  page.on('pageerror', (error) => {
    pageErrors.push(error.stack ?? error.message);
  });
  await page.addInitScript(() => {
    localStorage.setItem('announcement_hide_forever', 'true');
  });
  await page.goto(`/project/${projectId}/prompt-workshop`);
  await expect(page.getByRole('button', { name: '提示词 A点赞' })).toBeVisible({ timeout: 15_000 });
  expect(pageErrors, pageErrors.join('\n\n')).toEqual([]);
  await expect(page.getByRole('button', { name: '提示词 B点赞' })).toBeVisible();
};

test.describe('prompt workshop request ownership', () => {
  test('does not let an older list snapshot overwrite a completed like refresh', async ({ page }) => {
    const api = await installPromptWorkshopMocks(page);
    await openPromptWorkshop(page);

    await page.getByRole('button', { name: '提示词 A点赞' }).click();
    await api.waitForLikeAStart();

    api.armDelayedList();
    await page.getByRole('button', { name: '刷新' }).click();
    await api.waitForDelayedListStart();

    api.releaseLikeA();

    const likedButton = page.getByRole('button', { name: '提示词 A取消点赞' });
    await expect(likedButton).toBeVisible();
    await expect(likedButton).toContainText('1');

    api.releaseDelayedList();

    await expect(likedButton).toBeVisible();
    await expect(likedButton).toContainText('1');
    await expect(page.getByRole('button', { name: '提示词 A点赞' })).toHaveCount(0);
  });

  test('tracks concurrent imports independently and refreshes both download counts', async ({ page }) => {
    const api = await installPromptWorkshopMocks(page);
    await openPromptWorkshop(page);

    const importA = page.getByRole('button', { name: '提示词 A导入到本地' });
    const importB = page.getByRole('button', { name: '提示词 B导入到本地' });
    await importA.click();
    await api.waitForImportStart('item-a');
    await importB.click();
    await api.waitForImportStart('item-b');

    await expect(importA).toBeDisabled();
    await expect(importB).toBeDisabled();

    api.releaseImport('item-a');

    await expect(importA).toBeEnabled();
    await expect(importA).toContainText('1');
    await expect(importB).toBeDisabled();

    api.releaseImport('item-b');

    await expect(importB).toBeEnabled();
    await expect(importA).toContainText('1');
    await expect(importB).toContainText('1');
  });

  test('keeps the mutation result when the follow-up list refresh fails', async ({ page }) => {
    const api = await installPromptWorkshopMocks(page);
    await openPromptWorkshop(page);

    await page.getByRole('button', { name: '提示词 A点赞' }).click();
    await api.waitForLikeAStart();
    api.failNextListRefresh();
    api.releaseLikeA();

    const likedButton = page.getByRole('button', { name: '提示词 A取消点赞' });
    await expect(likedButton).toBeEnabled();
    await expect(likedButton).toContainText('1');
    await expect(page.getByText('点赞状态已更新，但列表刷新失败，请稍后手动刷新')).toBeVisible();
  });
});
