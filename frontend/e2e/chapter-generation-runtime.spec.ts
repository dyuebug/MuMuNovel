import { expect, test } from '@playwright/test';
import { generatedEditorPatch } from '../src/features/chapters/editorGeneration';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import {
  startChapterGenerationWorkflow,
  type ChapterGenerationRuntimePort,
} from '../src/features/chapters/workflows/generationRuntime';

const createSseResponse = (events: Array<Record<string, unknown>>) => {
  const payload = events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join('');
  return new Response(payload, {
    status: 200,
    headers: { 'Content-Type': 'text/event-stream' },
  });
};

const buildRuntimePort = (options: {
  chapterContent: string;
  streamEvents: Array<Record<string, unknown>>;
  candidateDraft?: { content?: string | null; content_preview?: string | null } | null;
  cancellationMessage?: string | null;
}) => {
  let refreshCount = 0;
  let candidateDraftRequestCount = 0;
  let taskStatusRequestCount = 0;
  const port: ChapterGenerationRuntimePort = {
    createTask: async () => ({ task_id: 'task-1', message: '任务已创建' }),
    getTaskStatus: async () => {
      taskStatusRequestCount += 1;
      return {
        batch_id: 'task-1',
        status: 'completed',
        total: 1,
        completed: 1,
      };
    },
    getChapter: async (id) => ({ id, project_id: 'project-1', title: '标题', revision: 'v2', content: options.chapterContent }),
    getCandidateDraftContent: async () => {
      candidateDraftRequestCount += 1;
      return options.candidateDraft ?? null;
    },
    fetchStream: async () => createSseResponse(options.streamEvents),
    wait: async () => undefined,
    getTrackedCancellationMessage: () => options.cancellationMessage ?? null,
    scheduleRefresh: (callback) => {
      refreshCount += 1;
      callback();
    },
  };

  return {
    port,
    getRefreshCount: () => refreshCount,
    getCandidateDraftRequestCount: () => candidateDraftRequestCount,
    getTaskStatusRequestCount: () => taskStatusRequestCount,
  };
};

test.describe('chapter generation runtime', () => {
  test('keeps the core workflow free of default infrastructure implementations', () => {
    const source = readFileSync(resolve(
      process.cwd(),
      'src/features/chapters/workflows/generationRuntime.ts',
    ), 'utf8');

    expect(source).not.toMatch(/await\s+import\s*\(/);
    expect(source).not.toMatch(/^import\s+(?!type\b).*services\//m);
    expect(source).not.toMatch(/^import\s+(?!type\b).*store\//m);
    expect(source).not.toMatch(/\bwindow\./);
    expect(source).not.toMatch(/\bfetch\s*\(/);
  });

  test('reconnects a dropped stream for the existing task and finalizes from persisted content', async () => {
    const { port } = buildRuntimePort({ chapterContent: '最终正文', streamEvents: [] });
    let creations = 0;
    let polls = 0;
    const subscriptions: string[] = [];
    port.createTask = async () => ({ task_id: 'task-' + ++creations, message: '' });
    port.fetchStream = async (url) => {
      subscriptions.push(url);
      return subscriptions.length === 1
        ? new Response(null, { status: 503 })
        : new Response('data:{"type":"analysis_started","task_id":"analysis-2"}\r\n\r\n');
    };
    port.getTaskStatus = async () => ({
      batch_id: 'task-1', status: ++polls === 1 ? 'running' : 'completed', total: 1, completed: polls - 1,
    });
    const run = await startChapterGenerationWorkflow({
      chapterId: 'chapter', refreshGenerationData: async () => undefined,
    }, port);
    await expect(run.completion).resolves.toMatchObject({ content: '最终正文', analysis_task_id: 'analysis-2' });
    expect(creations).toBe(1);
    expect(subscriptions).toEqual(Array(2).fill('/api/chapters/batch-generate/task-1/stream'));
  });

  for (const change of ['switch project', 'cancel'] as const) {
    test('ignores completion arriving after ' + change, async () => {
      const runtime = buildRuntimePort({ chapterContent: '过期正文', streamEvents: [] });
      let current = true;
      let cancelled = false;
      const contents: string[] = [];
      runtime.port.getTrackedCancellationMessage = () => cancelled ? '已取消' : null;
      runtime.port.getTaskStatus = async (_id, _projectId, isCurrent) => {
        current = change !== 'switch project';
        cancelled = change === 'cancel';
        expect(isCurrent?.()).toBe(current);
        return { batch_id: 'task-1', status: 'completed', total: 1, completed: 1 };
      };
      const run = await startChapterGenerationWorkflow({
        chapterId: 'chapter', isSessionActive: () => current,
        refreshGenerationData: async () => undefined, onProgress: (content) => contents.push(content),
      }, runtime.port);
      await expect(run.completion).rejects.toThrow(change === 'cancel' ? '已取消' : 'session expired');
      expect(contents).toEqual([]);
      expect(runtime.getRefreshCount()).toBe(0);
    });
  }

  test('a completed task cannot publish another project’s chapter', async () => {
    const runtime = buildRuntimePort({ chapterContent: '旧项目', streamEvents: [] });
    const contents: string[] = [];
    const run = await startChapterGenerationWorkflow({
      chapterId: 'chapter', projectId: 'project-2', onProgress: value => contents.push(value),
      refreshGenerationData: async () => undefined,
    }, runtime.port);
    await expect(run.completion).rejects.toThrow('Unexpected project');
    expect(contents).toEqual([]);
    expect(runtime.getRefreshCount()).toBe(0);
  });

  test('late poll and reconnected stream cannot regress progress or announce completion early', async () => {
    const { port } = buildRuntimePort({ chapterContent: '已保存', streamEvents: [] });
    let polls = 0;
    let released = 0;
    let subscriptions = 0;
    const progress: number[] = [];
    port.fetchStream = async () => {
      if (++subscriptions === 1) {
        return new Response(new ReadableStream({ cancel: () => { released += 1; } }), { status: 503 });
      }
      return createSseResponse([
        { type: 'progress', progress: 86 },
        { type: 'progress', progress: 20 },
        { type: 'progress', progress: 100 },
      ]);
    };
    port.wait = () => new Promise(resolve => setTimeout(resolve, 5));
    port.getTaskStatus = async () => ({
      batch_id: 'task-1', status: ++polls < 3 ? 'running' : 'completed', total: 1, completed: 0,
    });
    const run = await startChapterGenerationWorkflow({
      chapterId: 'chapter', refreshGenerationData: async () => undefined,
      onProgressUpdate: (_, percent) => progress.push(percent),
    }, port);
    await expect(run.completion).resolves.toMatchObject({ content: '已保存' });
    expect(released).toBe(1);
    expect(progress).toContain(86);
    expect(progress).toEqual([...progress].sort((a, b) => a - b));
    expect(progress.filter(value => value === 100)).toHaveLength(1);
    expect(progress.at(-1)).toBe(100);
  });

  test('returns persisted chapter content and analysis task after terminal completion', async () => {
    const runtime = buildRuntimePort({
      chapterContent: '正式章节正文',
      streamEvents: [
        { type: 'chunk', content: '流式正文' },
        { type: 'analysis_started', task_id: 'analysis-1' },
      ],
    });
    const progressContents: string[] = [];
    let refreshCount = 0;

    const started = await startChapterGenerationWorkflow({
      chapterId: 'chapter-1',
      projectId: 'project-1',
      refreshGenerationData: async () => {
        refreshCount += 1;
      },
      onProgress: (content) => progressContents.push(content),
    }, runtime.port);

    await expect(started.completion).resolves.toEqual({
      content: '正式章节正文',
      content_source: 'chapter',
      savedChapter: { id: 'chapter-1', project_id: 'project-1', title: '标题', revision: 'v2', content: '正式章节正文' },
      analysis_task_id: 'analysis-1',
      generation_task_id: 'task-1',
    });
    expect(progressContents).toEqual(['流式正文', '正式章节正文']);
    expect(runtime.getRefreshCount()).toBe(1);
    expect(refreshCount).toBe(1);
    expect(runtime.getCandidateDraftRequestCount()).toBe(0);
  });

  test('uses the streamed candidate draft when formal chapter content is still empty', async () => {
    const runtime = buildRuntimePort({
      chapterContent: '',
      streamEvents: [{
        type: 'result',
        data: {
          candidate_draft: {
            content: '待人工复核候选正文',
          },
        },
      }],
      candidateDraft: { content: '不应读取的后备候选正文' },
    });
    const progressUpdates: Array<{ message: string; progress: number }> = [];

    const started = await startChapterGenerationWorkflow({
      chapterId: 'chapter-1',
      refreshGenerationData: async () => undefined,
      onProgressUpdate: (message, progress) => progressUpdates.push({ message, progress }),
    }, runtime.port);

    await expect(started.completion).resolves.toEqual({
      content: '待人工复核候选正文',
      content_source: 'candidate_draft',
      analysis_task_id: undefined,
      generation_task_id: 'task-1',
    });
    expect(progressUpdates.at(-1)).toEqual({
      message: 'Generation completed. Candidate draft is ready for review.',
      progress: 100,
    });
    expect(runtime.getCandidateDraftRequestCount()).toBe(0);
  });

  test('stops before remote polling when the tracked task was cancelled locally', async () => {
    const runtime = buildRuntimePort({
      chapterContent: '',
      streamEvents: [],
      cancellationMessage: '用户已取消单章生成',
    });

    const started = await startChapterGenerationWorkflow({
      chapterId: 'chapter-1',
      refreshGenerationData: async () => undefined,
    }, runtime.port);

    await expect(started.completion).rejects.toThrow('用户已取消单章生成');
    expect(runtime.getTaskStatusRequestCount()).toBe(0);
    expect(runtime.getRefreshCount()).toBe(0);
  });
});

test('only an unchanged editor advances to the persisted generation revision', async () => {
  const { port } = buildRuntimePort({ chapterContent: '新正文', streamEvents: [] });
  const { completion } = await startChapterGenerationWorkflow({
    chapterId: 'chapter-1', projectId: 'project-1', refreshGenerationData: async () => undefined,
  }, port);
  const result = await completion;
  const base = { id: 'chapter-1', project_id: 'project-1', title: '标题', content: '旧正文', revision: 'v1' };
  const draft = { title: base.title, content: base.content, expected_revision: base.revision };
  expect(generatedEditorPatch(base, draft, result)).toEqual({ title: '标题', content: '新正文', expected_revision: 'v2' });
  for (const edit of [{ content: '本地草稿' }, { title: '本地标题' }, { expected_revision: 'old' }]) {
    expect(generatedEditorPatch(base, { ...draft, ...edit }, result)).toBeUndefined();
  }
  expect(generatedEditorPatch({ ...base, project_id: 'other' }, draft, result)).toBeUndefined();
  expect(generatedEditorPatch({ ...base, id: 'other' }, draft, result)).toBeUndefined();
  expect(generatedEditorPatch(base, draft, { ...result, savedChapter: undefined })).toBeUndefined();
  expect(generatedEditorPatch(base, draft, { ...result, content_source: 'candidate_draft' })).toEqual({ content: '新正文' });
});

test('chapter GET and POST streams use the configured API origin and propagate cancellation', async ({ page }) => {
  await page.goto('/src/services/core/httpClient.ts');
  const requests = await page.evaluate(async () => {
    const load = (path: string) => import(path);
    const { api } = await load('/src/services/core/httpClient.ts');
    const { defaultChapterGenerationRuntimePort: port } = await load('/src/features/chapters/workflows/generationRuntimeAdapter.ts');
    const { ssePost } = await load('/src/utils/sseClient.ts');
    api.defaults.baseURL = 'https://api.example.invalid/prefix/api/';
    const calls: Request[] = [];
    window.fetch = async (input, init) => {
      calls.push(new Request(input, init));
      return new Response('data: {"type":"done"}\n\n', { status: 200 });
    };
    const controller = new AbortController();
    await port.fetchStream('/api/chapters/batch-generate/task-1/stream', { signal: controller.signal });
    controller.abort();
    await ssePost('/api/chapters/1/partial-regenerate-stream', {});
    return calls.map(request => [request.url, request.credentials, request.method, request.signal.aborted]);
  });
  expect(requests).toEqual([
    ['https://api.example.invalid/prefix/api/chapters/batch-generate/task-1/stream', 'include', 'GET', true],
    ['https://api.example.invalid/prefix/api/chapters/1/partial-regenerate-stream', 'include', 'POST', true],
  ]);
});
