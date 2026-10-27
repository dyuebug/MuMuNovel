import { expect, test } from '@playwright/test';

import { startChapterAnalysisPolling } from '../src/features/chapters/analysisPollingRuntime';
import type { AnalysisTask } from '../src/types';
import type { SerialPollingTimer } from '../src/utils/serialPolling';

const task = (overrides: Partial<AnalysisTask> = {}): AnalysisTask => ({
  has_task: true,
  task_id: 'analysis-1',
  chapter_id: 'chapter-1',
  status: 'running',
  progress: 40,
  ...overrides,
});

const flushMicrotasks = async () => {
  for (let index = 0; index < 6; index += 1) {
    await Promise.resolve();
  }
};

const createTimerHarness = () => {
  let nextTimerId = 0;
  const callbacks = new Map<number, () => void>();
  const timer: SerialPollingTimer = {
    setTimeout: (callback) => {
      nextTimerId += 1;
      callbacks.set(nextTimerId, callback);
      return nextTimerId;
    },
    clearTimeout: (timerId) => {
      callbacks.delete(timerId);
    },
  };
  return {
    timer,
    pendingCount: () => callbacks.size,
    runNext: () => {
      const entry = callbacks.entries().next().value as [number, () => void] | undefined;
      if (!entry) throw new Error('No scheduled poll');
      callbacks.delete(entry[0]);
      entry[1]();
    },
  };
};

const baseOperations = () => ({
  isRetrying: () => false,
  isCancelledError: () => false,
  onTask: () => undefined,
  onMissingTask: () => undefined,
  onCompleted: async () => undefined,
  onFailed: () => undefined,
  onPollingError: () => undefined,
});

test.describe('chapter analysis polling runtime', () => {
  test('does not start another status request while a slow request is active', async () => {
    const timer = createTimerHarness();
    const releases: Array<(value: AnalysisTask) => void> = [];
    let statusCalls = 0;
    const stop = startChapterAnalysisPolling({
      ...baseOperations(),
      pollTask: async () => {
        statusCalls += 1;
        return new Promise<AnalysisTask>((resolve) => releases.push(resolve));
      },
    }, { timer: timer.timer, intervalMs: 10 });

    expect(statusCalls).toBe(1);
    expect(timer.pendingCount()).toBe(0);
    releases.shift()?.(task());
    await flushMicrotasks();
    expect(timer.pendingCount()).toBe(1);

    timer.runNext();
    expect(statusCalls).toBe(2);
    expect(timer.pendingCount()).toBe(0);
    stop();
    releases.shift()?.(task());
    await flushMicrotasks();
    expect(timer.pendingCount()).toBe(0);
  });

  test('completes once and keeps the owner valid through result synchronization', async () => {
    const timer = createTimerHarness();
    const ownerStates: boolean[] = [];
    let completedCalls = 0;
    startChapterAnalysisPolling({
      ...baseOperations(),
      pollTask: async () => task({ status: 'completed', progress: 100 }),
      onCompleted: async (_task, isOwnerActive) => {
        ownerStates.push(isOwnerActive());
        await Promise.resolve();
        ownerStates.push(isOwnerActive());
        completedCalls += 1;
      },
    }, { timer: timer.timer });
    await flushMicrotasks();

    expect(completedCalls).toBe(1);
    expect(ownerStates).toEqual([true, true]);
    expect(timer.pendingCount()).toBe(0);
  });

  test('stops after the configured consecutive error threshold', async () => {
    const timer = createTimerHarness();
    const exhausted: boolean[] = [];
    const stop = startChapterAnalysisPolling({
      ...baseOperations(),
      pollTask: async () => {
        throw new Error('temporary failure');
      },
      onPollingError: (_error, isExhausted) => exhausted.push(isExhausted),
    }, { timer: timer.timer, intervalMs: 10, maxConsecutiveErrors: 2 });
    await flushMicrotasks();
    expect(exhausted).toEqual([false]);
    expect(timer.pendingCount()).toBe(1);

    timer.runNext();
    await flushMicrotasks();
    expect(exhausted).toEqual([false, true]);
    expect(timer.pendingCount()).toBe(0);
    stop();
  });

  test('keeps polling retrying failures and resets consecutive errors after success', async () => {
    const timer = createTimerHarness();
    const responses: Array<AnalysisTask | Error> = [
      new Error('first failure'),
      task({
        status: 'failed',
        error_code: 'chapter_analysis_provider_failed',
        auto_recovered: true,
      }),
      new Error('second failure'),
    ];
    const exhausted: boolean[] = [];
    let terminalFailures = 0;
    const stop = startChapterAnalysisPolling({
      ...baseOperations(),
      pollTask: async () => {
        const response = responses.shift();
        if (response instanceof Error) throw response;
        if (!response) throw new Error('missing response');
        return response;
      },
      isRetrying: (value) => value.auto_recovered === true,
      onFailed: () => {
        terminalFailures += 1;
      },
      onPollingError: (_error, isExhausted) => exhausted.push(isExhausted),
    }, { timer: timer.timer, intervalMs: 10, maxConsecutiveErrors: 2 });
    await flushMicrotasks();
    expect(exhausted).toEqual([false]);

    timer.runNext();
    await flushMicrotasks();
    expect(terminalFailures).toBe(0);
    expect(timer.pendingCount()).toBe(1);

    timer.runNext();
    await flushMicrotasks();
    expect(exhausted).toEqual([false, false]);
    expect(timer.pendingCount()).toBe(1);
    stop();
  });

  test('ignores a response after the polling owner stops', async () => {
    const timer = createTimerHarness();
    let release: ((value: AnalysisTask) => void) | undefined;
    let projections = 0;
    const stop = startChapterAnalysisPolling({
      ...baseOperations(),
      pollTask: async () => new Promise<AnalysisTask>((resolve) => {
        release = resolve;
      }),
      onTask: () => {
        projections += 1;
      },
    }, { timer: timer.timer });

    stop();
    release?.(task());
    await flushMicrotasks();
    expect(projections).toBe(0);
    expect(timer.pendingCount()).toBe(0);
  });

  test('stops a page-owned poll when the task no longer exists', async () => {
    const timer = createTimerHarness();
    let missingCalls = 0;
    startChapterAnalysisPolling({
      ...baseOperations(),
      pollTask: async () => task({ has_task: false, status: 'none' }),
      onMissingTask: () => {
        missingCalls += 1;
      },
    }, { timer: timer.timer, stopOnMissingTask: true });
    await flushMicrotasks();

    expect(missingCalls).toBe(1);
    expect(timer.pendingCount()).toBe(0);
  });

  test('treats a consumer callback failure as terminal instead of retrying it', async () => {
    const timer = createTimerHarness();
    const pollingErrors: Array<{ error: unknown; exhausted: boolean }> = [];
    let taskCalls = 0;
    startChapterAnalysisPolling({
      ...baseOperations(),
      pollTask: async () => {
        taskCalls += 1;
        return task();
      },
      onTask: () => {
        throw new Error('projection failed');
      },
      onPollingError: (error, exhausted) => pollingErrors.push({ error, exhausted }),
    }, { timer: timer.timer, intervalMs: 10 });
    await flushMicrotasks();

    expect(taskCalls).toBe(1);
    expect(pollingErrors).toHaveLength(1);
    expect(pollingErrors[0].exhausted).toBe(true);
    expect(pollingErrors[0].error).toEqual(new Error('projection failed'));
    expect(timer.pendingCount()).toBe(0);
  });
});
