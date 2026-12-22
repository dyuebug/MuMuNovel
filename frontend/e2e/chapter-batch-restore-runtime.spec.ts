import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  createBatchGenerationRestoreRuntime,
  type BatchGenerationActiveTaskLookup,
  type BatchGenerationRestoreOptions,
} from '../src/features/chapters/batch-generation/restoreRuntime';
import type {
  BatchProgressState,
} from '../src/features/chapters/batch-generation/types';

const PROJECT_ID = 'project-restore-runtime';
const TASK_ID = 'batch-restore-runtime';
const ACTIVE_TASK: BatchGenerationActiveTaskLookup = {
  has_active_task: true,
  task: {
    batch_id: TASK_ID,
    status: 'running',
    total: 4,
    completed: 1,
    current_chapter_number: 2,
    checkpoint: { progress: 25 },
  },
};

const createOptions = (
  events: string[],
  overrides: Partial<BatchGenerationRestoreOptions> = {},
): BatchGenerationRestoreOptions => ({
  projectId: PROJECT_ID,
  getPersistedTaskMeta: () => ({
    startChapterNumber: 1,
    count: 4,
    autoAnalyze: true,
  }),
  rememberTaskMeta: (taskId: string) => events.push(`remember:${taskId}`),
  setBatchTaskId: (taskId: string | null) => events.push(`task:${taskId}`),
  setBatchProgress: (progress: BatchProgressState | null) => (
    events.push(`progress:${progress?.progress_percent ?? 'none'}`)
  ),
  setBatchGenerating: (value: boolean) => events.push(`generating:${value}`),
  setBatchGenerateVisible: (value: boolean) => events.push(`visible:${value}`),
  startBatchPolling: (taskId: string) => events.push(`poll:${taskId}`),
  isRestoreSessionActive: () => true,
  ...overrides,
});

test.describe('batch generation restore runtime', () => {
  test('keeps restore coordination free of default infrastructure dependencies', async () => {
    const source = await readFile(
      new URL('../src/features/chapters/batch-generation/restoreRuntime.ts', import.meta.url),
      'utf8',
    );

    expect(source).not.toMatch(/from ['"]antd['"]/);
    expect(source).not.toMatch(/trackedClient/);
    expect(source).not.toMatch(/services\//);
    expect(source).not.toMatch(/useBackgroundTaskStore/);
    expect(source).not.toMatch(/\bwindow\b/);
    expect(source).not.toMatch(/\bconsole\b/);
  });

  test('requeries after revisiting the project and rejects the earlier store update', async () => {
    const guards: Array<() => boolean> = [];
    const events: string[] = [];
    let active = true;
    let release: (value: BatchGenerationActiveTaskLookup) => void;
    const delayed = new Promise<BatchGenerationActiveTaskLookup>((resolve) => { release = resolve; });
    const runtime = createBatchGenerationRestoreRuntime({
      getActiveBatchGenerateTask: async (_projectId, guard) => {
        guards.push(guard);
        return guards.length === 1 ? delayed : { has_active_task: false, task: null };
      },
      reportError: () => events.push('error'),
      showRestoredMessage: () => events.push('restored'),
    });
    const old = runtime.restoreActiveTask(createOptions(events, { isRestoreSessionActive: () => active }));
    active = false;
    await runtime.restoreActiveTask(createOptions(events));
    expect(guards).toHaveLength(2);
    expect(guards[0]()).toBe(false);
    release!(ACTIVE_TASK);
    await old;
    expect(events).toEqual([]);
  });

  test('restores active task state in a deterministic order', async () => {
    const events: string[] = [];
    const runtime = createBatchGenerationRestoreRuntime({
      getActiveBatchGenerateTask: async () => ACTIVE_TASK,
      reportError: (error) => events.push(`error:${String(error)}`),
      showRestoredMessage: () => events.push('message'),
    });

    await runtime.restoreActiveTask(createOptions(events));

    expect(events).toEqual([
      `remember:${TASK_ID}`,
      `task:${TASK_ID}`,
      'progress:25',
      'generating:true',
      'visible:false',
      `poll:${TASK_ID}`,
      'message',
    ]);
  });

  test('deduplicates same-project requests and only applies the latest restore call', async () => {
    const firstEvents: string[] = [];
    const secondEvents: string[] = [];
    let requestCount = 0;
    let releaseRequest: ((value: BatchGenerationActiveTaskLookup) => void) | undefined;
    const response = new Promise<BatchGenerationActiveTaskLookup>((resolve) => {
      releaseRequest = resolve;
    });
    const runtime = createBatchGenerationRestoreRuntime({
      getActiveBatchGenerateTask: () => {
        requestCount += 1;
        return response;
      },
      reportError: () => undefined,
      showRestoredMessage: () => secondEvents.push('message'),
    });

    const first = runtime.restoreActiveTask(createOptions(firstEvents));
    const second = runtime.restoreActiveTask(createOptions(secondEvents));
    releaseRequest?.(ACTIVE_TASK);
    await Promise.all([first, second]);

    expect(requestCount).toBe(1);
    expect(firstEvents).toEqual([]);
    expect(secondEvents).toContain(`poll:${TASK_ID}`);
    expect(secondEvents.filter((event) => event === 'message')).toHaveLength(1);
  });

  test('does not apply a response after the restore session becomes stale', async () => {
    const events: string[] = [];
    const runtime = createBatchGenerationRestoreRuntime({
      getActiveBatchGenerateTask: async () => ACTIVE_TASK,
      reportError: (error) => events.push(`error:${String(error)}`),
      showRestoredMessage: () => events.push('message'),
    });

    await runtime.restoreActiveTask(createOptions(events, {
      isRestoreSessionActive: () => false,
    }));

    expect(events).toEqual([]);
  });

  test('keeps the session idle when the project has no active batch task', async () => {
    const events: string[] = [];
    const runtime = createBatchGenerationRestoreRuntime({
      getActiveBatchGenerateTask: async () => ({
        has_active_task: false,
        task: null,
      }),
      reportError: (error) => events.push(`error:${String(error)}`),
      showRestoredMessage: () => events.push('message'),
    });

    await runtime.restoreActiveTask(createOptions(events));

    expect(events).toEqual([]);
  });

  test('reports active failures and allows a later restore request to retry', async () => {
    const events: string[] = [];
    let requestCount = 0;
    const runtime = createBatchGenerationRestoreRuntime({
      getActiveBatchGenerateTask: async () => {
        requestCount += 1;
        if (requestCount === 1) {
          throw new Error('restore unavailable');
        }
        return ACTIVE_TASK;
      },
      reportError: (error) => events.push(`error:${(error as Error).message}`),
      showRestoredMessage: () => events.push('message'),
    });

    await runtime.restoreActiveTask(createOptions(events));
    await runtime.restoreActiveTask(createOptions(events));

    expect(requestCount).toBe(2);
    expect(events[0]).toBe('error:restore unavailable');
    expect(events).toContain(`poll:${TASK_ID}`);
  });
});
