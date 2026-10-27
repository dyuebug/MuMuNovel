import { expect, test, type Page, type Route } from '@playwright/test';

import type { MCPPlugin } from '../src/types';

const fulfillJson = async (route: Route, body: unknown, status = 200) => {
  await route.fulfill({
    status,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(body),
  });
};

const buildPlugin = (id: string, name: string): MCPPlugin => ({
  id,
  plugin_name: id,
  display_name: name,
  description: `${name} description`,
  plugin_type: 'http',
  category: 'search',
  server_url: `https://example.com/${id}`,
  headers: {},
  enabled: false,
  status: 'inactive',
  created_at: '2026-08-14T00:00:00Z',
});

const installMcpPluginMocks = async (page: Page) => {
  const plugins = new Map<string, MCPPlugin>([
    ['plugin-a', buildPlugin('plugin-a', '插件 A')],
    ['plugin-b', buildPlugin('plugin-b', '插件 B')],
  ]);
  let pluginListRequestCount = 0;
  let releasePluginA: (() => void) | undefined;
  const pluginARelease = new Promise<void>((resolve) => {
    releasePluginA = resolve;
  });
  let resolvePluginAStarted: (() => void) | undefined;
  const pluginAStarted = new Promise<void>((resolve) => {
    resolvePluginAStarted = resolve;
  });

  await page.route('**/api/**', async (route) => {
    await fulfillJson(route, {});
  });
  await page.route('**/api/auth/user', async (route) => {
    await fulfillJson(route, {
      id: 'mcp-plugins-e2e-user',
      username: 'mcp-plugins-e2e-user',
      is_admin: true,
    });
  });
  await page.route(/\/api\/settings(?:\?.*)?$/, async (route) => {
    await fulfillJson(route, {
      api_provider: 'openai',
      provider_type: 'openai',
      api_base_url: 'https://api.example.com/v1',
      llm_model: 'test-model',
      api_backup_urls: [],
      fallback_strategy: 'auto',
    });
  });
  await page.route(/\/api\/mcp\/plugins(?:\?.*)?$/, async (route) => {
    pluginListRequestCount += 1;
    await fulfillJson(route, [...plugins.values()]);
  });
  await page.route(/\/api\/mcp\/plugins\/(plugin-a|plugin-b)\/test(?:\?.*)?$/, async (route) => {
    const match = new URL(route.request().url()).pathname.match(/\/(plugin-a|plugin-b)\/test$/);
    const pluginId = match?.[1] ?? '';
    if (pluginId === 'plugin-a') {
      resolvePluginAStarted?.();
      await pluginARelease;
    }

    const current = plugins.get(pluginId);
    if (current) {
      plugins.set(pluginId, {
        ...current,
        enabled: true,
        status: 'active',
        last_test_at: '2026-08-14T00:01:00Z',
      });
    }
    await fulfillJson(route, {
      success: true,
      message: `${pluginId} test succeeded`,
      tools_count: 1,
      response_time_ms: 25,
      suggestions: [],
    });
  });

  return {
    pluginListRequestCount: () => pluginListRequestCount,
    releasePluginA: () => releasePluginA?.(),
    waitForPluginAStart: () => pluginAStarted,
  };
};

test.describe('MCP plugin request ownership', () => {
  test('keeps the latest plugin list when an older initialization request finishes last', async ({ page }) => {
    const oldPlugin = buildPlugin('old-plugin', '旧插件');
    const newPlugin = buildPlugin('new-plugin', '新插件');
    let pluginListRequestCount = 0;
    let settingsRequestCount = 0;
    let releaseOldList: (() => void) | undefined;
    const oldListRelease = new Promise<void>((resolve) => {
      releaseOldList = resolve;
    });
    let releaseCurrentSettings: (() => void) | undefined;
    const currentSettingsRelease = new Promise<void>((resolve) => {
      releaseCurrentSettings = resolve;
    });

    await page.addInitScript(() => {
      localStorage.setItem('announcement_hide_forever', 'true');
    });
    await page.route('**/api/**', async (route) => {
      await fulfillJson(route, {});
    });
    await page.route('**/api/auth/user', async (route) => {
      await fulfillJson(route, {
        id: 'mcp-plugins-initialization-user',
        username: 'mcp-plugins-initialization-user',
        is_admin: true,
      });
    });
    await page.route(/\/api\/settings(?:\?.*)?$/, async (route) => {
      settingsRequestCount += 1;
      if (settingsRequestCount >= 2) {
        await currentSettingsRelease;
      }
      await fulfillJson(route, {
        api_provider: 'openai',
        provider_type: 'openai',
        api_base_url: 'https://api.example.com/v1',
        llm_model: 'test-model',
        api_backup_urls: [],
        fallback_strategy: 'auto',
      });
    });
    await page.route(/\/api\/mcp\/plugins(?:\?.*)?$/, async (route) => {
      pluginListRequestCount += 1;
      if (pluginListRequestCount === 1) {
        await oldListRelease;
        await fulfillJson(route, [oldPlugin]);
        return;
      }
      await fulfillJson(route, [newPlugin]);
    });

    await page.goto('/mcp-plugins');

    await expect.poll(() => pluginListRequestCount).toBeGreaterThanOrEqual(2);
    await expect.poll(() => settingsRequestCount).toBeGreaterThanOrEqual(2);
    await expect(page.getByText('恢复插件目录与运行诊断')).toBeVisible();

    releaseOldList?.();

    await expect(page.getByText('恢复插件目录与运行诊断')).toBeVisible();
    releaseCurrentSettings?.();

    await expect(page.getByText('恢复插件目录与运行诊断')).toHaveCount(0);
    await expect(page.getByTestId('mcp-plugin-new-plugin')).toBeVisible();
    await expect(page.getByTestId('mcp-plugin-old-plugin')).toHaveCount(0);
  });

  test('refreshes state after independently completed plugin tests', async ({ page }) => {
    await page.addInitScript(() => {
      localStorage.setItem('announcement_hide_forever', 'true');
      localStorage.setItem('mcp_verified_config', JSON.stringify({
        provider: 'openai',
        baseUrl: 'https://api.example.com/v1',
        model: 'test-model',
        backupUrls: [],
        fallbackStrategy: 'auto',
        status: 'supported',
        testedAt: new Date().toISOString(),
      }));
    });
    const api = await installMcpPluginMocks(page);

    await page.goto('/mcp-plugins');
    const pluginATest = page.getByRole('button', { name: '插件 A测试连接' });
    const pluginBTest = page.getByRole('button', { name: '插件 B测试连接' });
    await expect(pluginATest).toBeEnabled();
    await expect(pluginBTest).toBeEnabled();
    const initialPluginListRequestCount = api.pluginListRequestCount();

    await pluginATest.click();
    await api.waitForPluginAStart();
    await pluginBTest.click();

    await expect.poll(api.pluginListRequestCount).toBe(initialPluginListRequestCount + 1);
    await expect(page.getByTestId('mcp-plugin-plugin-a').getByText('运行中', { exact: true })).toHaveCount(0);
    await expect(page.getByTestId('mcp-plugin-plugin-b').getByText('运行中', { exact: true })).toBeVisible();

    api.releasePluginA();

    await expect.poll(api.pluginListRequestCount).toBe(initialPluginListRequestCount + 2);
    await expect(page.getByTestId('mcp-plugin-plugin-a').getByText('运行中', { exact: true })).toBeVisible();
    await expect(page.getByTestId('mcp-plugin-plugin-b').getByText('运行中', { exact: true })).toBeVisible();
  });
});
