import { expect, test } from '@playwright/test';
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
    getChapterContent: async () => options.chapterContent,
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
