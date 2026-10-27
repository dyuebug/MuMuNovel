import { expect, test, type Page, type Route } from '@playwright/test';

import type { Relationship } from '../src/services/modules/relationships';

const projectId = 'relationships-request-ownership-project';

const fulfillJson = async (route: Route, body: unknown, status = 200) => {
  await route.fulfill({
    status,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(body),
  });
};

const relationship = (id: string, name: string): Relationship => ({
  id,
  project_id: projectId,
  character_from_id: 'character-a',
  character_to_id: 'character-b',
  relationship_type_id: null,
  relationship_name: name,
  intimacy_level: 60,
  status: 'active',
  description: `${name}描述`,
  started_at: null,
  ended_at: null,
  source: 'manual',
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:00Z',
});

const installRelationshipMocks = async (page: Page) => {
  const relationships = new Map<string, Relationship>([
    ['relationship-a', relationship('relationship-a', '盟友 A')],
    ['relationship-b', relationship('relationship-b', '盟友 B')],
  ]);
  const deleteStarted = new Map<string, Promise<void>>();
  const resolveDeleteStarted = new Map<string, () => void>();
  const deleteRelease = new Map<string, Promise<void>>();
  const resolveDeleteRelease = new Map<string, () => void>();
  for (const relationshipId of relationships.keys()) {
    deleteStarted.set(relationshipId, new Promise<void>((resolve) => {
      resolveDeleteStarted.set(relationshipId, resolve);
    }));
    deleteRelease.set(relationshipId, new Promise<void>((resolve) => {
      resolveDeleteRelease.set(relationshipId, resolve);
    }));
  }

  let resolveCreateStarted: (() => void) | undefined;
  const createStarted = new Promise<void>((resolve) => {
    resolveCreateStarted = resolve;
  });
  let resolveCreateRelease: (() => void) | undefined;
  const createRelease = new Promise<void>((resolve) => {
    resolveCreateRelease = resolve;
  });
  let resolveUpdateStarted: (() => void) | undefined;
  const updateStarted = new Promise<void>((resolve) => {
    resolveUpdateStarted = resolve;
  });
  let resolveUpdateRelease: (() => void) | undefined;
  const updateRelease = new Promise<void>((resolve) => {
    resolveUpdateRelease = resolve;
  });

  let listRequestCount = 0;
  let createRequestCount = 0;
  let updateRequestCount = 0;
  let failNextList = false;

  await page.addInitScript(() => {
    localStorage.setItem('announcement_hide_forever', 'true');
  });
  await page.route('**/api/**', async (route) => {
    await fulfillJson(route, {});
  });
  await page.route('**/api/auth/user', async (route) => {
    await fulfillJson(route, {
      id: 'relationships-e2e-user',
      username: 'relationships-e2e-user',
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
      title: '关系请求所有权测试',
      description: 'Relationships request ownership project',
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
  await page.route(`**/api/characters/project/${projectId}`, async (route) => {
    await fulfillJson(route, {
      total: 2,
      items: [
        {
          id: 'character-a',
          project_id: projectId,
          name: '角色 A',
          is_organization: false,
          status: 'active',
        },
        {
          id: 'character-b',
          project_id: projectId,
          name: '角色 B',
          is_organization: false,
          status: 'active',
        },
      ],
    });
  });
  await page.route(/\/api\/relationships\/types(?:\?.*)?$/, async (route) => {
    await fulfillJson(route, [{
      id: 1,
      name: '盟友',
      category: 'social',
      reverse_name: '盟友',
      icon: '',
    }]);
  });
  await page.route(new RegExp(`/api/relationships/project/${projectId}(?:\\?.*)?$`), async (route) => {
    listRequestCount += 1;
    if (failNextList) {
      failNextList = false;
      await fulfillJson(route, { detail: 'temporary relationship list failure' }, 503);
      return;
    }
    await fulfillJson(route, [...relationships.values()]);
  });
  await page.route(/\/api\/relationships\/(relationship-a|relationship-b)(?:\?.*)?$/, async (route) => {
    const relationshipId = new URL(route.request().url()).pathname.split('/').at(-1) ?? '';
    if (route.request().method() === 'DELETE') {
      resolveDeleteStarted.get(relationshipId)?.();
      await deleteRelease.get(relationshipId);
      relationships.delete(relationshipId);
      await fulfillJson(route, { message: '关系删除成功', id: relationshipId });
      return;
    }
    if (route.request().method() === 'PUT') {
      updateRequestCount += 1;
      resolveUpdateStarted?.();
      await updateRelease;
      const current = relationships.get(relationshipId);
      if (!current) {
        await fulfillJson(route, { detail: 'relationship not found' }, 404);
        return;
      }
      const payload = route.request().postDataJSON() as Partial<Relationship>;
      const updated = { ...current, ...payload };
      relationships.set(relationshipId, updated);
      await fulfillJson(route, updated);
      return;
    }
    await fulfillJson(route, relationships.get(relationshipId) ?? {}, 200);
  });
  await page.route(/\/api\/relationships(?:\?.*)?$/, async (route) => {
    if (route.request().method() !== 'POST') {
      await fulfillJson(route, [...relationships.values()]);
      return;
    }
    createRequestCount += 1;
    resolveCreateStarted?.();
    await createRelease;
    const payload = route.request().postDataJSON() as {
      character_from_id: string;
      character_to_id: string;
      relationship_name: string;
      intimacy_level?: number;
      description?: string;
    };
    const created: Relationship = {
      ...relationship('relationship-created', payload.relationship_name),
      character_from_id: payload.character_from_id,
      character_to_id: payload.character_to_id,
      intimacy_level: payload.intimacy_level ?? 50,
      description: payload.description,
    };
    relationships.set(created.id, created);
    await fulfillJson(route, created, 201);
  });

  return {
    failNextListRefresh: () => {
      failNextList = true;
    },
    getCreateRequestCount: () => createRequestCount,
    getListRequestCount: () => listRequestCount,
    getUpdateRequestCount: () => updateRequestCount,
    releaseCreate: () => resolveCreateRelease?.(),
    releaseDelete: (relationshipId: string) => resolveDeleteRelease.get(relationshipId)?.(),
    releaseUpdate: () => resolveUpdateRelease?.(),
    waitForCreateStart: () => createStarted,
    waitForDeleteStart: (relationshipId: string) => (
      deleteStarted.get(relationshipId) ?? Promise.resolve()
    ),
    waitForUpdateStart: () => updateStarted,
  };
};

const openRelationships = async (page: Page) => {
  const pageErrors: string[] = [];
  let rejectFirstPageError: ((error: Error) => void) | undefined;
  const firstPageError = new Promise<never>((_, reject) => {
    rejectFirstPageError = reject;
  });
  page.on('pageerror', (error) => {
    const diagnostic = error.stack ?? error.message;
    pageErrors.push(diagnostic);
    rejectFirstPageError?.(new Error(diagnostic));
    rejectFirstPageError = undefined;
  });
  await page.goto(`/project/${projectId}/relationships`);
  const deleteA = page.getByRole('button', { name: '删除关系 盟友 A' });
  await Promise.race([
    deleteA.waitFor({ state: 'visible', timeout: 15_000 }),
    firstPageError,
  ]);
  await expect(deleteA).toBeVisible();
  await expect(page.getByRole('button', { name: '删除关系 盟友 B' })).toBeVisible();
  expect(pageErrors, pageErrors.join('\n\n')).toEqual([]);
};

const confirmDelete = async (page: Page, relationshipName: string) => {
  await page.getByRole('button', { name: `删除关系 ${relationshipName}` }).click();
  const tooltip = page.getByRole('tooltip').last();
  await tooltip.getByRole('button', { name: /删\s*除/ }).click();
  await expect(page.getByRole('tooltip')).toHaveCount(0);
};

test.describe('relationships request ownership', () => {
  test('keeps different relationship deletes independent and refreshes after each write', async ({ page }) => {
    const api = await installRelationshipMocks(page);
    await openRelationships(page);
    const initialListRequestCount = api.getListRequestCount();
    const deleteA = page.getByRole('button', { name: '删除关系 盟友 A' });
    const deleteB = page.getByRole('button', { name: '删除关系 盟友 B' });

    await confirmDelete(page, '盟友 A');
    await api.waitForDeleteStart('relationship-a');
    await expect(deleteA).toBeDisabled();
    await expect(deleteB).toBeEnabled();

    await confirmDelete(page, '盟友 B');
    await api.waitForDeleteStart('relationship-b');
    await expect(deleteA).toBeDisabled();
    await expect(deleteB).toBeDisabled();

    api.releaseDelete('relationship-b');
    await expect(deleteB).toHaveCount(0);
    await expect(deleteA).toBeDisabled();
    await expect.poll(api.getListRequestCount).toBe(initialListRequestCount + 1);

    api.releaseDelete('relationship-a');
    await expect(deleteA).toHaveCount(0);
    await expect.poll(api.getListRequestCount).toBe(initialListRequestCount + 2);
  });

  test('keeps the confirmed deletion when the write-after-read refresh fails', async ({ page }) => {
    const api = await installRelationshipMocks(page);
    await openRelationships(page);
    const initialListRequestCount = api.getListRequestCount();

    await confirmDelete(page, '盟友 A');
    await api.waitForDeleteStart('relationship-a');
    api.failNextListRefresh();
    api.releaseDelete('relationship-a');

    await expect(page.getByRole('button', { name: '删除关系 盟友 A' })).toHaveCount(0);
    await expect(page.getByText('关系已删除，但关系列表刷新失败，请手动刷新')).toBeVisible();
    await expect(page.getByText('删除关系失败', { exact: true })).toHaveCount(0);
    await expect.poll(api.getListRequestCount).toBe(initialListRequestCount + 1);
  });

  test('disables the create form while one create request is pending', async ({ page }) => {
    const api = await installRelationshipMocks(page);
    await openRelationships(page);

    await page.getByRole('button', { name: '添加新关系' }).click();
    const dialog = page.getByRole('dialog');
    await dialog.getByLabel('角色A').click();
    await page.getByText('角色 A', { exact: true }).last().click();
    await dialog.getByLabel('关系类型').fill('新盟友');
    await dialog.getByLabel('角色B').click();
    await page.getByText('角色 B', { exact: true }).last().click();
    await expect(dialog.getByLabel('状态')).toHaveCount(0);

    const submit = dialog.locator('button[type="submit"]');
    await expect(submit).toHaveText(/创\s*建/);
    await submit.click();
    await api.waitForCreateStart();
    await expect(submit).toBeDisabled();
    await expect.poll(api.getCreateRequestCount).toBe(1);

    api.releaseCreate();
    await expect(page.getByRole('button', { name: '编辑关系 新盟友' })).toBeVisible();
    expect(api.getCreateRequestCount()).toBe(1);
  });

  test('disables the edit form while one update request is pending', async ({ page }) => {
    const api = await installRelationshipMocks(page);
    await openRelationships(page);

    await page.getByRole('button', { name: '编辑关系 盟友 A' }).click();
    const dialog = page.getByRole('dialog');
    await dialog.getByLabel('关系类型').fill('战友 A');
    const submit = dialog.locator('button[type="submit"]');
    await expect(submit).toHaveText(/更\s*新/);
    await submit.click();
    await api.waitForUpdateStart();
    await expect(submit).toBeDisabled();
    await expect.poll(api.getUpdateRequestCount).toBe(1);

    api.releaseUpdate();
    await expect(page.getByRole('button', { name: '编辑关系 战友 A' })).toBeVisible();
    expect(api.getUpdateRequestCount()).toBe(1);
  });
});
