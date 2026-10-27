import { expect, test, type Page, type Route } from '@playwright/test';

type TemplateState = {
  templateKey: string;
  templateName: string;
  isActive: boolean;
};

const fulfillJson = async (route: Route, body: unknown, status = 200) => {
  await route.fulfill({
    status,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(body),
  });
};

const buildTemplate = (template: TemplateState) => ({
  id: `id-${template.templateKey}`,
  user_id: 'prompt-template-e2e-user',
  template_key: template.templateKey,
  template_name: template.templateName,
  template_content: `${template.templateName} content`,
  description: `${template.templateName} description`,
  category: '章节生成',
  parameters: '[]',
  is_active: template.isActive,
  is_system_default: false,
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:00Z',
});

const buildSyncStatus = (template: TemplateState) => ({
  template_key: template.templateKey,
  template_name: template.templateName,
  category: '章节生成',
  has_custom_template: true,
  is_active: template.isActive,
  sync_status: 'customized',
  is_diff_from_system: true,
  is_legacy_default: false,
  can_auto_sync: false,
  can_sync_to_default: true,
});

const installPromptTemplateMocks = async (page: Page) => {
  const templates = new Map<string, TemplateState>([
    ['template-a', {
      templateKey: 'template-a',
      templateName: '模板 A',
      isActive: false,
    }],
    ['template-b', {
      templateKey: 'template-b',
      templateName: '模板 B',
      isActive: false,
    }],
  ]);
  let categoriesRequestCount = 0;
  let releaseTemplateA: (() => void) | undefined;
  const templateARelease = new Promise<void>((resolve) => {
    releaseTemplateA = resolve;
  });
  let resolveTemplateAStarted: (() => void) | undefined;
  const templateAStarted = new Promise<void>((resolve) => {
    resolveTemplateAStarted = resolve;
  });

  await page.route('**/api/**', async (route) => {
    await fulfillJson(route, {});
  });
  await page.route('**/api/auth/user', async (route) => {
    await fulfillJson(route, {
      id: 'prompt-template-e2e-user',
      username: 'prompt-template-e2e-user',
      is_admin: true,
    });
  });
  await page.route('**/api/prompt-templates/sync-status**', async (route) => {
    await fulfillJson(route, {
      total: templates.size,
      managed_only: true,
      items: [...templates.values()].map(buildSyncStatus),
    });
  });
  await page.route('**/api/prompt-templates/categories', async (route) => {
    categoriesRequestCount += 1;
    const items = [...templates.values()].map(buildTemplate);
    await fulfillJson(route, [{
      category: '章节生成',
      count: items.length,
      templates: items,
    }]);
  });
  await page.route(/\/api\/prompt-templates\/(?:template-a|template-b)(?:\?.*)?$/, async (route) => {
    const request = route.request();
    const templateKey = new URL(request.url()).pathname.split('/').at(-1) ?? '';
    if (request.method() !== 'PUT' || !templates.has(templateKey)) {
      await fulfillJson(route, { detail: 'unexpected prompt template request' }, 404);
      return;
    }

    if (templateKey === 'template-a') {
      resolveTemplateAStarted?.();
      await templateARelease;
    }

    const body = request.postDataJSON() as { is_active?: boolean };
    const current = templates.get(templateKey);
    if (current) {
      templates.set(templateKey, {
        ...current,
        isActive: body.is_active === true,
      });
    }
    await fulfillJson(route, buildTemplate(templates.get(templateKey)!));
  });

  return {
    categoriesRequestCount: () => categoriesRequestCount,
    releaseTemplateA: () => releaseTemplateA?.(),
    waitForTemplateAStart: () => templateAStarted,
  };
};

test.describe('prompt template request ownership', () => {
  test('refreshes both independently completed template mutations', async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem('announcement_hide_forever', 'true');
    });
    const api = await installPromptTemplateMocks(page);

    await page.goto('/prompt-templates');
    const templateASwitch = page.getByRole('switch', { name: '模板 A启用状态' });
    const templateBSwitch = page.getByRole('switch', { name: '模板 B启用状态' });
    await expect(templateASwitch).not.toBeChecked();
    await expect(templateBSwitch).not.toBeChecked();

    await templateASwitch.click();
    await api.waitForTemplateAStart();
    await templateBSwitch.click();

    await expect.poll(api.categoriesRequestCount).toBe(2);
    await expect(templateBSwitch).toBeChecked();
    await expect(templateASwitch).not.toBeChecked();

    api.releaseTemplateA();

    await expect.poll(api.categoriesRequestCount).toBe(3);
    await expect(templateASwitch).toBeChecked();
    await expect(templateBSwitch).toBeChecked();
  });
});
