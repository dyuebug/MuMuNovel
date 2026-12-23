import { expect, test, type Page, type Route } from '@playwright/test';

import type { User } from '../src/types';

interface UserState extends User {
  is_active: boolean;
}

const fulfillJson = async (route: Route, body: unknown, status = 200) => {
  await route.fulfill({
    status,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(body),
  });
};

const buildUser = (id: string, username: string, createdAt: string): UserState => ({
  user_id: id,
  username,
  display_name: username,
  trust_level: 1,
  is_admin: false,
  is_active: true,
  linuxdo_id: '',
  created_at: createdAt,
  last_login: '',
});

const installUserManagementMocks = async (page: Page) => {
  const users = new Map<string, UserState>([
    ['user-a', buildUser('user-a', '用户 A', '2026-08-14T01:00:00Z')],
    ['user-b', buildUser('user-b', '用户 B', '2026-08-14T02:00:00Z')],
  ]);
  const toggleStarted = new Map<string, Promise<void>>();
  const resolveToggleStarted = new Map<string, () => void>();
  const toggleRelease = new Map<string, Promise<void>>();
  const resolveToggleRelease = new Map<string, () => void>();
  for (const userId of users.keys()) {
    toggleStarted.set(userId, new Promise<void>((resolve) => {
      resolveToggleStarted.set(userId, resolve);
    }));
    toggleRelease.set(userId, new Promise<void>((resolve) => {
      resolveToggleRelease.set(userId, resolve);
    }));
  }

  let listRequestCount = 0;
  let failNextList = false;

  await page.addInitScript(() => {
    localStorage.setItem('announcement_hide_forever', 'true');
  });
  await page.route('**/api/**', async (route) => {
    await fulfillJson(route, {});
  });
  await page.route('**/api/auth/user', async (route) => {
    await fulfillJson(route, {
      id: 'user-management-admin',
      username: 'user-management-admin',
      is_admin: true,
    });
  });
  await page.route(/\/api\/admin\/users(?:\?.*)?$/, async (route) => {
    listRequestCount += 1;
    if (failNextList) {
      failNextList = false;
      await fulfillJson(route, { detail: 'temporary user list failure' }, 503);
      return;
    }
    await fulfillJson(route, {
      total: users.size,
      users: [...users.values()],
    });
  });
  await page.route(/\/api\/admin\/users\/(user-a|user-b)\/toggle-status(?:\?.*)?$/, async (route) => {
    const userId = new URL(route.request().url()).pathname.split('/').at(-2) ?? '';
    resolveToggleStarted.get(userId)?.();
    await toggleRelease.get(userId);

    const user = users.get(userId);
    if (!user) {
      await fulfillJson(route, { detail: 'user not found' }, 404);
      return;
    }
    const request = route.request().postDataJSON() as { is_active?: boolean };
    user.is_active = request.is_active !== false;
    await fulfillJson(route, {
      success: true,
      message: 'updated',
      is_active: user.is_active,
    });
  });

  return {
    failNextListRefresh: () => {
      failNextList = true;
    },
    getListRequestCount: () => listRequestCount,
    releaseToggle: (userId: string) => resolveToggleRelease.get(userId)?.(),
    waitForToggleStart: (userId: string) => toggleStarted.get(userId) ?? Promise.resolve(),
  };
};

const openUserManagement = async (page: Page) => {
  const pageErrors: string[] = [];
  page.on('pageerror', (error) => {
    pageErrors.push(error.stack ?? error.message);
  });
  await page.goto('/user-management');
  await expect(page.getByRole('button', { name: '用户 A禁用' })).toBeVisible({ timeout: 15_000 });
  await expect(page.getByRole('button', { name: '用户 B禁用' })).toBeVisible();
  // 默认模拟返回空的监控响应，管理操作仍应正常工作。
  await expect(page.getByTestId('runtime-metrics')).toContainText('指标暂不可用');
  expect(pageErrors, pageErrors.join('\n\n')).toEqual([]);
};

const startToggle = async (
  page: Page,
  accessibleName: string,
  dismissExistingConfirm = false,
) => {
  if (dismissExistingConfirm) {
    await page
      .getByRole('tooltip')
      .getByRole('button', { name: /取\s*消/ })
      .click();
    await expect(page.getByRole('tooltip')).toHaveCount(0);
  }
  await page.getByRole('button', { name: accessibleName }).click();
  await page
    .getByRole('tooltip')
    .last()
    .getByRole('button', { name: /确\s*定/ })
    .click();
};

test.describe('user management request ownership', () => {
  test('keeps different users independent and refreshes after every successful mutation', async ({ page }) => {
    const api = await installUserManagementMocks(page);
    await openUserManagement(page);
    const initialListRequestCount = api.getListRequestCount();

    const disableA = page.getByRole('button', { name: '用户 A禁用' });
    const disableB = page.getByRole('button', { name: '用户 B禁用' });

    await startToggle(page, '用户 A禁用');
    await api.waitForToggleStart('user-a');
    await expect(disableA).toBeDisabled();
    await expect(disableB).toBeEnabled();

    await startToggle(page, '用户 B禁用', true);
    await api.waitForToggleStart('user-b');
    await expect(disableA).toBeDisabled();
    await expect(disableB).toBeDisabled();

    api.releaseToggle('user-b');
    await expect(page.getByRole('button', { name: '用户 B启用' })).toBeEnabled();
    await expect(disableA).toBeDisabled();
    await expect.poll(api.getListRequestCount).toBe(initialListRequestCount + 1);

    api.releaseToggle('user-a');
    await expect(page.getByRole('button', { name: '用户 A启用' })).toBeEnabled();
    await expect(page.getByRole('button', { name: '用户 B启用' })).toBeEnabled();
    await expect.poll(api.getListRequestCount).toBe(initialListRequestCount + 2);
  });

  test('keeps the confirmed status when the write-after-read refresh fails', async ({ page }) => {
    const api = await installUserManagementMocks(page);
    await openUserManagement(page);
    const initialListRequestCount = api.getListRequestCount();

    await startToggle(page, '用户 A禁用');
    await api.waitForToggleStart('user-a');
    api.failNextListRefresh();
    api.releaseToggle('user-a');

    await expect(page.getByRole('button', { name: '用户 A启用' })).toBeEnabled();
    await expect(page.getByText('用户已禁用，但用户列表刷新失败，请手动刷新')).toBeVisible();
    await expect(page.getByText('禁用用户失败', { exact: true })).toHaveCount(0);
    await expect.poll(api.getListRequestCount).toBe(initialListRequestCount + 1);
  });
});
