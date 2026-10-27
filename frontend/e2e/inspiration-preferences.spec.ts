import { expect, test, type Page, type Route } from '@playwright/test';
import type { InspirationContext, InspirationStep } from '../src/services/modules/inspiration';
import {
  appendInspirationPreference,
  buildInspirationContext,
  normalizeInspirationPreferences,
} from '../src/features/inspiration/sessionContext';

type TaskRequest = {
  task_type: string;
  payload: {
    step?: InspirationStep;
    context?: InspirationContext;
    feedback?: string;
    previous_options?: string[];
  };
  checkpoint?: Record<string, unknown>;
};

const initialIdea = '小镇夜班面包师与邻居，想写温暖日常';
const preference = '不要阴谋，不要拯救世界，想要小人物生活感';
const titles = ['凌晨的面包店', '街角灯还亮着', '夜班邻居'];
const revisedTitles = ['等面团发起来', '邻居留了一盏灯', '一袋明天的面包'];
const descriptions = ['她学着为早起的邻居留一袋面包。', '夜班里，两个陌生人开始互相照顾。', '旧街的店铺变化，让她重新想起留下的理由。'];

const fulfillJson = (route: Route, body: unknown) => route.fulfill({
  status: 200, contentType: 'application/json', body: JSON.stringify(body),
});

const taskStatus = (taskId: string, taskType: string, result: unknown, checkpoint?: unknown) => ({
  task_id: taskId, task_type: taskType, status: 'completed', progress: 100,
  message: '完成', result, error: null, checkpoint,
  created_at: new Date().toISOString(), updated_at: new Date().toISOString(),
  completed_at: new Date().toISOString(),
});

const resultFor = (request: TaskRequest) => ({
  options: request.payload.step === 'title'
    ? (request.task_type === 'inspiration_refine_options' ? revisedTitles : titles)
    : request.payload.step === 'description' ? descriptions
      : request.payload.step === 'theme' ? ['在平凡生活里互相照顾', '允许自己慢一点', '留下也是一种选择']
        : ['日常', '都市', '治愈'],
  session_context: request.payload.context,
  research_query: '面包师夜班生活',
  research_assets: [],
  research_status: 'not_performed',
});

const installMocks = async (
  page: Page,
  respond: (request: TaskRequest, index: number) => unknown = resultFor,
) => {
  const requests: TaskRequest[] = [];
  const statuses = new Map<string, ReturnType<typeof taskStatus>>();
  await page.addInitScript(() => localStorage.setItem('announcement_hide_forever', 'true'));
  await page.route('**/api/**', route => fulfillJson(route, {}));
  await page.route('**/api/auth/user', route => fulfillJson(route, { id: 'inspiration-test', username: 'test', is_admin: true }));
  await page.route('**/api/background-tasks?**', route => fulfillJson(route, { total: 0, items: [] }));
  await page.route('**/api/settings', route => fulfillJson(route, { provider: 'openai', model: 'test-model' }));
  await page.route('**/api/background-tasks/*', route => {
    const id = route.request().url().split('/').pop() || '';
    return fulfillJson(route, statuses.get(id) ?? {});
  });
  await page.route('**/api/background-tasks', async route => {
    const request = route.request().postDataJSON() as TaskRequest;
    requests.push(request);
    const status = taskStatus(`inspiration-test-${requests.length}`, request.task_type,
      respond(request, requests.length), request.checkpoint);
    statuses.set(status.task_id, status);
    await fulfillJson(route, status);
  });
  return requests;
};

const sendIdea = async (page: Page) => {
  await page.goto('/inspiration');
  await page.getByPlaceholder(/女法医穿回案发前一天/).fill(initialIdea);
  await page.getByRole('button', { name: /发送/ }).click();
  await expect(page.getByText(titles[0], { exact: true })).toBeVisible();
};

const refine = async (page: Page, feedback: string) => {
  await page.getByRole('button', { name: '不太满意？告诉我你的想法' }).last().click();
  await page.getByPlaceholder(/不要阴谋，想要小人物生活感/).fill(feedback);
  await page.getByRole('button', { name: '重新生成', exact: true }).last().click();
};

const seedCache = async (page: Page, currentStep: string, preferences?: unknown) => {
  await page.goto('/inspiration');
  await expect(page.locator('textarea').first()).toBeVisible();
  await page.evaluate(({ step, feedback, idea, options }) => {
    localStorage.setItem('inspiration_conversation_cache', JSON.stringify({
      messages: [
        { type: 'ai', content: '你好' },
        { type: 'user', content: idea },
        { type: 'ai', content: '请选择', options: step === 'confirm' ? ['⚡ 智能补全并创建', '🔄 重新开始'] : options, step: step === 'confirm' ? undefined : 'title', canRefine: step !== 'confirm' },
      ],
      currentStep: step, initialIdea: idea, preferences: feedback,
      wizardData: { title: step === 'confirm' ? '夜班' : undefined },
      selectedOptions: [], lastFailedRequest: null, timestamp: Date.now(),
    }));
  }, { step: currentStep, feedback: preferences, idea: initialIdea, options: titles });
  await page.reload();
};

test('bounds feedback and keeps displayed options separate from explicit preferences', () => {
  expect(normalizeInspirationPreferences(undefined)).toEqual([]);
  expect(normalizeInspirationPreferences([null, 4, '', '好'])).toEqual(['好']);
  const feedback = Array.from({ length: 20 }, (_, index) => `偏好${index}`);
  expect(normalizeInspirationPreferences(feedback)).toEqual(feedback.slice(-12));
  expect(Array.from(normalizeInspirationPreferences(['人'.repeat(1200)])[0])).toHaveLength(1000);
  expect(appendInspirationPreference(['不要奇幻'], '现在允许一点奇幻')).toEqual(['不要奇幻', '现在允许一点奇幻']);
  const context = buildInspirationContext({}, ['温暖日常'], [
    { type: 'ai', step: 'title', options: feedback },
    { type: 'user', step: 'title', options: ['不是候选'] },
    { type: 'ai', step: 'theme', options: ['不是本步骤'] },
  ], 'title');
  expect(context.recent_options).toEqual(feedback.slice(-18));
  expect(context.preferences).toEqual(['温暖日常']);
});

test('carries explicit feedback across refinement, reload and the next wizard step', async ({ page }) => {
  const requests = await installMocks(page);
  await sendIdea(page);
  await refine(page, preference);
  await expect(page.getByText(revisedTitles[0], { exact: true })).toBeVisible();
  expect(requests[1].payload.context?.preferences).toEqual([preference]);
  expect(requests[1].payload.context?.recent_options).toEqual(titles);
  expect(requests[1].payload.previous_options).toEqual(titles);
  expect(requests[1].checkpoint?.inspiration_context).toEqual(requests[1].payload.context);
  await page.reload();
  await page.getByText(revisedTitles[0], { exact: true }).click();
  await expect(page.getByText(descriptions[0], { exact: true })).toBeVisible();
  expect(requests[2].payload.context).toMatchObject({
    initial_idea: initialIdea, title: revisedTitles[0], preferences: [preference],
  });
  expect(requests[2].payload.context?.recent_options).toEqual([]);
  await expect(page.getByText(/已结合联网检索/)).toHaveCount(0);
  await expect(page.getByText(/本轮未执行联网检索/).first()).toBeVisible();
});

test('keeps later preference corrections in order without inventing dislikes', async ({ page }) => {
  const requests = await installMocks(page);
  await sendIdea(page);
  await refine(page, '不要奇幻');
  await expect(page.getByText(revisedTitles[0], { exact: true })).toBeVisible();
  await refine(page, '现在允许一点奇幻，只换表达，保留人物');
  await expect.poll(() => requests.length).toBe(3);
  expect(requests[2].payload.context?.preferences).toEqual(['不要奇幻', '现在允许一点奇幻，只换表达，保留人物']);
  expect(requests[2].payload.context?.recent_options).toEqual([...titles, ...revisedTitles]);
});

for (const researchStatus of [undefined, 'used'] as const) {
  test(`does not claim research use for ${researchStatus ?? 'legacy'} status without evidence`, async ({ page }) => {
    await installMocks(page, request => ({
      ...resultFor(request),
      research_status: researchStatus,
      research_assets: researchStatus === 'used' ? [] : [{ title: '旧缓存资料' }],
    }));
    await sendIdea(page);
    await expect(page.getByText(/已结合联网检索/)).toHaveCount(0);
    await expect(page.getByText(/本轮未执行联网检索/).first()).toBeVisible();
  });
}

test('accepts legacy cache without preference fields', async ({ page }) => {
  const requests = await installMocks(page);
  await seedCache(page, 'title');
  await page.getByText(titles[0], { exact: true }).click();
  await expect(page.getByText(descriptions[0], { exact: true })).toBeVisible();
  expect(requests[0].payload.context?.preferences).toEqual([]);
});

test('restores preferences and selected facts from a background result without local cache', async ({ page }) => {
  const requests = await installMocks(page);
  const context = { initial_idea: initialIdea, title: titles[0], preferences: [preference] };
  await page.route('**/api/background-tasks/recovered-inspiration', route => fulfillJson(route,
    taskStatus('recovered-inspiration', 'inspiration_generate_options', {
      options: descriptions, session_context: context, research_query: '生活资料', research_assets: [],
    }, { inspiration_step: 'description' })));
  await page.goto('/inspiration?task_id=recovered-inspiration');
  await page.getByText(descriptions[0], { exact: true }).click();
  await expect.poll(() => requests.length).toBe(1);
  expect(requests[0].payload.step).toBe('theme');
  expect(requests[0].payload.context).toMatchObject({ ...context, description: descriptions[0] });
  await expect(page.getByText(/已结合联网检索/)).toHaveCount(0);
});

test('restores context from the checkpoint when a legacy result has no session context', async ({ page }) => {
  const requests = await installMocks(page);
  const context = { initial_idea: initialIdea, title: titles[0], preferences: [preference] };
  await page.route('**/api/background-tasks/legacy-result', route => fulfillJson(route,
    taskStatus('legacy-result', 'inspiration_generate_options', { options: descriptions }, {
      inspiration_step: 'description', inspiration_context: context,
    })));
  await page.goto('/inspiration?task_id=legacy-result');
  await page.getByText(descriptions[0], { exact: true }).click();
  await expect.poll(() => requests.length).toBe(1);
  expect(requests[0].payload.step).toBe('theme');
  expect(requests[0].payload.context).toMatchObject({ ...context, description: descriptions[0] });
});

test('clears stale legacy resume keys without polling the obsolete task', async ({ page }) => {
  await installMocks(page);
  const staleRequests: string[] = [];
  page.on('request', request => {
    if (request.url().includes('/api/background-tasks/stale-inspiration')) staleRequests.push(request.url());
  });
  await page.addInitScript(() => {
    localStorage.setItem('inspiration_task_id', 'stale-inspiration');
    localStorage.setItem('inspiration_current_step', 'idea');
  });
  await page.goto('/inspiration');
  await expect(page.locator('textarea').first()).toBeVisible();
  await expect.poll(() => page.evaluate(() => [
    localStorage.getItem('inspiration_task_id'), localStorage.getItem('inspiration_current_step'),
  ])).toEqual([null, null]);
  expect(staleRequests).toEqual([]);
});

test('allows feedback and progression after a temporary error and successful retry', async ({ page }) => {
  const requests = await installMocks(page, (request, index) => index === 1
    ? { options: ['重新生成', '我自己输入书名'], error: 'AI上游服务暂时不可用' }
    : resultFor(request));
  await page.goto('/inspiration');
  await page.getByPlaceholder(/女法医穿回案发前一天/).fill(initialIdea);
  await page.getByRole('button', { name: /发送/ }).click();
  await page.getByText('重新生成', { exact: true }).click();
  await expect(page.getByRole('button', { name: '不太满意？告诉我你的想法' })).toBeVisible();
  await page.getByText(titles[0], { exact: true }).click();
  await expect(page.getByText(descriptions[0], { exact: true })).toBeVisible();
  expect(requests[2].payload.step).toBe('description');
});

test('manual input after a failed description generation remains a description', async ({ page }) => {
  const requests = await installMocks(page, (request, index) => index === 2
    ? { options: ['重新生成', '我自己输入'], error: 'AI上游服务暂时不可用' }
    : resultFor(request));
  await sendIdea(page);
  await page.getByText(titles[0], { exact: true }).click();
  await expect(page.getByText('我自己输入', { exact: true })).toBeVisible();
  const custom = '她和邻居在夜班里互相照顾，慢慢找到留下来的理由。';
  await page.getByPlaceholder(/输入自定义内容/).fill(custom);
  await page.getByRole('button', { name: /发送/ }).click();
  await expect.poll(() => requests.length).toBe(3);
  expect(requests[2].payload.step).toBe('theme');
  expect(requests[2].payload.context).toMatchObject({ title: titles[0], description: custom });
});

test('restores feedback controls after refinement fails', async ({ page }) => {
  await installMocks(page, (request, index) => index === 2
    ? { options: [], error: '暂时不可用' } : resultFor(request));
  await sendIdea(page);
  await refine(page, preference);
  await expect(page.getByRole('button', { name: '不太满意？告诉我你的想法' })).toBeVisible();
  await refine(page, '保留生活感，只换书名表达');
  await expect(page.getByText(revisedTitles[0], { exact: true })).toBeVisible();
});

test('quick completion carries cached creative preferences', async ({ page }) => {
  const requests = await installMocks(page, request => request.task_type === 'inspiration_quick_generate'
    ? { title: '夜班', description: descriptions[0], theme: '相互照顾', genre: ['日常'], narrative_perspective: '第三人称' }
    : resultFor(request));
  await seedCache(page, 'confirm', [preference]);
  await page.getByText('⚡ 智能补全并创建', { exact: true }).click();
  await expect.poll(() => requests.length).toBe(1);
  expect(requests[0].payload.context).toEqual({ initial_idea: initialIdea, preferences: [preference] });
});

for (const action of ['retry', 'manual'] as const) {
  test(`restores a temporary background failure with context for ${action}`, async ({ page }) => {
    const requests = await installMocks(page);
    const context = { initial_idea: initialIdea, title: titles[0], preferences: [preference] };
    await page.route('**/api/background-tasks/recovered-failure', route => fulfillJson(route,
      taskStatus('recovered-failure', 'inspiration_generate_options', {
        options: ['重新生成', '我自己输入简介'], error: 'AI上游服务暂时不可用',
        session_context: context, research_status: 'not_performed', research_query: '面包师生活',
      }, { inspiration_step: 'description' })));
    await page.goto('/inspiration?task_id=recovered-failure');
    await expect(page.getByText('重新生成', { exact: true })).toBeVisible();
    if (action === 'retry') {
      await page.getByText('重新生成', { exact: true }).click();
      await expect(page.getByText(descriptions[0], { exact: true })).toBeVisible();
      expect(requests[0].payload.step).toBe('description');
      expect(requests[0].payload.context).toMatchObject(context);
    } else {
      await page.getByText('我自己输入', { exact: true }).click();
      await page.getByPlaceholder(/输入自定义内容/).fill(descriptions[0]);
      await page.getByRole('button', { name: /发送/ }).click();
      await expect.poll(() => requests.length).toBe(1);
      expect(requests[0].payload.step).toBe('theme');
      expect(requests[0].payload.context).toMatchObject({ ...context, description: descriptions[0] });
    }
  });
}

test('treats temporary fallback actions as controls instead of story choices', async ({ page }) => {
  const requests = await installMocks(page, (request, index) => index === 2
    ? { options: ['让AI重新生成', '我自己输入简介', '暂时关闭联网搜索后再试'], error: '暂时不可用' }
    : resultFor(request));
  await sendIdea(page);
  await page.getByText(titles[0], { exact: true }).click();
  await page.getByText('我自己输入简介', { exact: true }).click();
  expect(requests).toHaveLength(2);
  await page.getByText('暂时关闭联网搜索后再试', { exact: true }).click();
  await expect(page.getByText(descriptions[0], { exact: true })).toBeVisible();
  expect(requests[2].payload.step).toBe('description');
  expect(requests[2].payload.context?.description).toBeUndefined();
  expect(requests[2].payload).toMatchObject({ enable_web_research: false });
});

test('allows legacy structural-repair retry wording', async ({ page }) => {
  const requests = await installMocks(page, (request, index) => index === 1
    ? { options: ['让AI重新生成', '我自己输入'], error: 'AI生成格式错误' }
    : resultFor(request));
  await page.goto('/inspiration');
  await page.getByPlaceholder(/女法医穿回案发前一天/).fill(initialIdea);
  await page.getByRole('button', { name: /发送/ }).click();
  await page.getByText('让AI重新生成', { exact: true }).click();
  await expect(page.getByText(titles[0], { exact: true })).toBeVisible();
  expect(requests[1].payload.step).toBe('title');
});

test('keeps preference continuity through genre refinement and the full wizard', async ({ page }) => {
  const requests = await installMocks(page);
  await sendIdea(page);
  await refine(page, preference);
  await page.getByText(revisedTitles[0], { exact: true }).click();
  await page.getByText(descriptions[0], { exact: true }).click();
  await page.getByText('在平凡生活里互相照顾', { exact: true }).click();
  await page.getByText('日常', { exact: true }).click();
  await refine(page, '类型以准确为主，不要添加悬疑');
  await expect.poll(() => requests.length).toBe(6);
  for (const request of requests.slice(2, 5)) {
    expect(request.payload.context?.preferences).toEqual([preference]);
    expect(request.payload.context?.recent_options).toEqual([]);
  }
  await expect(page.getByRole('button', { name: '确认选择 (0)', exact: true })).toHaveCount(1);
  expect(requests[5].payload.context?.preferences).toEqual([preference, '类型以准确为主，不要添加悬疑']);
  expect(requests[5].payload.context?.recent_options).toEqual(['日常', '都市', '治愈']);
  await page.getByText('日常', { exact: true }).last().click();
  await page.getByRole('button', { name: '确认选择 (1)', exact: true }).click();
  await page.getByText('第三人称', { exact: true }).click();
  await page.getByText('📚 一对多模式', { exact: true }).click();
  await expect(page.getByText('✅ 确认创建', { exact: true })).toBeVisible();
  const cache = await page.evaluate(() => JSON.parse(localStorage.getItem('inspiration_conversation_cache') || '{}'));
  expect(cache.currentStep).toBe('confirm');
  expect(cache.preferences).toEqual([preference, '类型以准确为主，不要添加悬疑']);
  expect(cache.wizardData).toMatchObject({ title: revisedTitles[0], description: descriptions[0], genre: ['日常'] });
});
