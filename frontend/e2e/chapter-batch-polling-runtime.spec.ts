import { expect, test } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

import {
  createBatchGenerationPollingRuntime,
  type BatchGenerationPollingRuntimePort,
  type StartBatchGenerationPollingOptions,
} from '../src/features/chapters/batch-generation/pollingRuntime';
import type { ChapterBatchGenerateStatusResponse } from '../src/services/modules/chapterTaskTypes';
import type { Chapter } from '../src/types';

const flush = async () => {
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
};

const chapter: Chapter = {
  id: 'chapter-1',
  project_id: 'project-1',
  chapter_number: 1,
  title: '第一章',
  content: '正文',
  status: 'completed',
  word_count: 2,
};

const buildStatus = (
  overrides: Partial<ChapterBatchGenerateStatusResponse> = {},
): ChapterBatchGenerateStatusResponse => ({
  batch_id: 'batch-1',
  status: 'running',
  total: 3,
  completed: 1,
  current_chapter_number: 2,
  checkpoint: { progress: 40 },
  ...overrides,
});

const buildHarness = (getStatus: BatchGenerationPollingRuntimePort['getStatus']) => {
  let nextHandle = 1;
  const timeouts = new Map<number, () => void>();
  const deferred = new Map<number, () => void>();
  const clearedTimeouts: number[] = [];
  const cancelledDeferred: number[] = [];
  const messages: Array<{ type: string; content: string }> = [];
  const errors: string[] = [];
  const port: BatchGenerationPollingRuntimePort = {
    getStatus,
    timer: {
      setTimeout: (callback) => {
        const handle = nextHandle++;
        timeouts.set(handle, callback);
        return handle;
      },
      clearTimeout: (handle) => {
        clearedTimeouts.push(handle);
        timeouts.delete(handle);
      },
    },
    scheduleNonUrgentRefresh: (callback) => {
      const handle = nextHandle++;
      deferred.set(handle, callback);
      return () => {
        cancelledDeferred.push(handle);
        deferred.delete(handle);
      };
    },
    showMessage: (type, content) => messages.push({ type, content }),
    reportError: (context) => errors.push(context),
  };
  return {
    runtime: createBatchGenerationPollingRuntime(port),
    timeouts,
    deferred,
    clearedTimeouts,
    cancelledDeferred,
    messages,
    errors,
  };
};

const buildOptions = (
  overrides: Partial<StartBatchGenerationPollingOptions> = {},
) => {
  const events: string[] = [];
  const notifications: Array<{ title: string; body: string; type?: string }> = [];
  let closeCount = 0;
  let generating = true;
  const options: StartBatchGenerationPollingOptions = {
    taskId: 'batch-1',
    projectId: 'project-1',
    projectTitle: '测试项目',
    refreshChapters: async () => {
      events.push('chapters');
      return [chapter];
    },
    loadAnalysisTasks: async () => {
      events.push('analysis');
    },
    reloadCurrentProject: async () => {
      events.push('project');
    },
    setBatchProgress: () => events.push('progress'),
    setBatchGenerating: (value) => {
      generating = value;
      events.push(`generating:${value}`);
    },
    resolveTaskMeta: () => ({
      projectId: 'project-1',
      startChapterNumber: 1,
      count: 3,
      autoAnalyze: true,
    }),
    removeTaskMeta: () => events.push('remove-meta'),
    triggerDeferredBatchAnalysis: () => {
      events.push('deferred-analysis');
    },
    showBrowserNotification: (title, body, type) => notifications.push({ title, body, type }),
    closeBatchUi: () => {
      closeCount += 1;
    },
    isPollingSessionActive: () => true,
    ...overrides,
  };
  return {
    options,
    events,
    notifications,
    getCloseCount: () => closeCount,
    getGenerating: () => generating,
  };
};

test.describe('batch generation polling runtime', () => {
  test('keeps the polling state machine free of default UI and browser infrastructure', () => {
    const source = readFileSync(resolve(
      process.cwd(),
      'src/features/chapters/batch-generation/pollingRuntime.ts',
    ), 'utf8');

    expect(source).not.toMatch(/from ['"]antd['"]/);
    expect(source).not.toMatch(/trackedClient/);
    expect(source).not.toMatch(/\bwindow\./);
    expect(source).not.toMatch(/\bconsole\./);
    expect(source).toContain("from '../../../utils/serialPolling'");
    expect(source).not.toMatch(/\b(?:setInterval|clearInterval|pollInFlight)\b/);
  });

  test('finishes completed tasks with ordered refresh, analysis and delayed close', async () => {
    const harness = buildHarness(async () => buildStatus({ status: 'completed', completed: 3 }));
    const state = buildOptions();

    harness.runtime(state.options);
    await flush();

    expect(state.events).toEqual([
      'progress',
      'generating:false',
      'chapters',
      'analysis',
      'project',
      'deferred-analysis',
      'remove-meta',
    ]);
    expect(state.getGenerating()).toBe(false);
    expect(harness.messages).toEqual([{
      type: 'success',
      content: '批量生成完成，共生成 3 章。',
    }]);
    expect(state.notifications).toEqual([{
      title: '批量生成已完成',
      body: '项目“测试项目”已完成 3 章生成。',
      type: 'success',
    }]);
    expect(harness.timeouts.size).toBe(1);
    harness.timeouts.values().next().value?.();
    expect(state.getCloseCount()).toBe(1);
    expect(harness.errors).toEqual([]);
  });

  test('surfaces manual-review failures without reporting a generic error', async () => {
    const harness = buildHarness(async () => buildStatus({
      status: 'failed',
      error_message: '当前内容已保留，请人工确认',
      review_required: true,
      failed_chapters: [{
        chapter_number: 2,
        error: '当前内容已保留，请人工确认',
        quality_gate_decision: 'manual_review',
        quality_gate_failed_metrics: ['连贯性', '节奏'],
      }],
    }));
    const state = buildOptions({ resolveTaskMeta: () => undefined });

    harness.runtime(state.options);
    await flush();

    expect(harness.messages).toEqual([{
      type: 'warning',
      content: '批量生成需人工复核：当前内容已保留，请人工确认（关注：连贯性、节奏）',
    }]);
    expect(state.notifications).toEqual([{
      title: '批量生成需人工复核',
      body: '当前内容已保留，请人工确认（关注：连贯性、节奏）',
      type: 'info',
    }]);
  });

  test('invalidates an older same-task session before applying its delayed response', async () => {
    let releaseFirst: ((status: ChapterBatchGenerateStatusResponse) => void) | undefined;
    let requestCount = 0;
    const guards: Array<() => boolean> = [];
    const harness = buildHarness(async (_id, _projectId, isCurrent) => {
      guards.push(isCurrent);
      requestCount += 1;
      if (requestCount === 1) {
        return new Promise((resolve) => {
          releaseFirst = resolve;
        });
      }
      return buildStatus();
    });
    const first = buildOptions();
    const second = buildOptions();

    harness.runtime(first.options);
    harness.runtime(second.options);
    releaseFirst?.(buildStatus({ completed: 2 }));
    await flush();

    expect(first.events).toEqual([]);
    expect(guards.map((guard) => guard())).toEqual([false, true]);
    expect(second.events).toContain('progress');
  });

  test('does not schedule another poll while a status request is still running', async () => {
    let releaseStatus: ((status: ChapterBatchGenerateStatusResponse) => void) | undefined;
    let requestCount = 0;
    const harness = buildHarness(async () => {
      requestCount += 1;
      return new Promise((resolve) => {
        releaseStatus = resolve;
      });
    });
    const state = buildOptions();
    const session = harness.runtime(state.options);
    await flush();

    expect(requestCount).toBe(1);
    expect(harness.timeouts.size).toBe(0);

    releaseStatus?.(buildStatus({ completed: 0 }));
    await flush();

    expect(state.events).toContain('progress');
    expect(harness.timeouts.size).toBe(1);
    session.stop();
  });

  test('reports a status request failure and retries on the next polling cycle', async () => {
    let requestCount = 0;
    const harness = buildHarness(async () => {
      requestCount += 1;
      if (requestCount === 1) throw new Error('temporary failure');
      return buildStatus({ completed: 0 });
    });
    const state = buildOptions();
    const session = harness.runtime(state.options);
    await flush();

    expect(harness.errors).toEqual(['Failed to poll batch generate task.']);
    expect(harness.timeouts.size).toBe(1);

    const [pollingTimeoutId, runNextPoll] = harness.timeouts.entries().next().value ?? [];
    expect(pollingTimeoutId).toBeDefined();
    harness.timeouts.delete(pollingTimeoutId);
    runNextPoll?.();
    await flush();

    expect(requestCount).toBe(2);
    expect(state.events).toContain('progress');
    session.stop();
  });

  test('cancels a pending progress refresh before the final refresh', async () => {
    let completed = false;
    const harness = buildHarness(async () => completed ? buildStatus({ status: 'completed', completed: 3 }) : buildStatus());
    const state = buildOptions();
    const session = harness.runtime(state.options);
    await flush();
    expect(harness.deferred.size).toBe(1);
    completed = true;
    harness.timeouts.values().next().value?.();
    await flush();
    expect(harness.deferred.size).toBe(0);
    expect(state.events.filter((event) => event === 'chapters')).toHaveLength(1);
    session.stop();
  });

  test('terminal responses schedule only the close timeout', async () => {
    const harness = buildHarness(async () => buildStatus({ status: 'completed', completed: 3 }));
    const state = buildOptions();
    const session = harness.runtime(state.options);
    await flush();

    session.stop();

    expect(harness.clearedTimeouts).toHaveLength(1);
    expect(harness.cancelledDeferred).toHaveLength(0);
    expect(harness.timeouts.size).toBe(0);
    expect(harness.deferred.size).toBe(0);
  });
});
