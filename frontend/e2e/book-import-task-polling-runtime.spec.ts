import { expect, test } from '@playwright/test';

import { startBookImportTaskPolling } from '../src/features/book-import/taskPollingRuntime';
import type { BookImportTask } from '../src/types';
import type { SerialPollingTimer } from '../src/utils/serialPolling';

const flushMicrotasks = async () => {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
};

const createTimerHarness = () => {
  let nextTimerId = 0;
  const callbacks = new Map<number, { callback: () => void; delayMs: number }>();
  const timer: SerialPollingTimer = {
    setTimeout: (callback, delayMs) => {
      nextTimerId += 1;
      callbacks.set(nextTimerId, { callback, delayMs });
      return nextTimerId;
    },
    clearTimeout: (timerId) => {
      callbacks.delete(timerId);
    },
  };
  return {
    timer,
    pendingDelays: () => [...callbacks.values()].map(({ delayMs }) => delayMs),
    runNext: () => {
      const entry = callbacks.entries().next().value as [
        number,
        { callback: () => void; delayMs: number },
      ] | undefined;
      if (!entry) throw new Error('No scheduled poll');
      callbacks.delete(entry[0]);
      entry[1].callback();
    },
  };
};

const task = (status: BookImportTask['status'] = 'running'): BookImportTask => ({
  task_id: 'book-task-1',
  status,
  progress: 50,
  message: status,
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:01Z',
});

const createOperations = (overrides: Partial<Parameters<typeof startBookImportTaskPolling>[0]> = {}) => ({
  pollTask: async () => task(),
  isCancelledError: () => false,
  isMissingTaskError: () => false,
  onTask: () => undefined,
  onMissingTask: () => undefined,
  onPollingError: () => undefined,
  ...overrides,
});

test.describe('book import task polling runtime', () => {
  test('preserves the initial delay and never overlaps slow requests', async () => {
    const timer = createTimerHarness();
    const releases: Array<(value: BookImportTask) => void> = [];
    let activeRequests = 0;
    let maxActiveRequests = 0;
    const stop = startBookImportTaskPolling(createOperations({
      pollTask: () => {
        activeRequests += 1;
        maxActiveRequests = Math.max(maxActiveRequests, activeRequests);
        return new Promise<BookImportTask>((resolve) => releases.push((value) => {
          activeRequests -= 1;
          resolve(value);
        }));
      },
    }), { intervalMs: 1500, timer: timer.timer });

    expect(timer.pendingDelays()).toEqual([1500]);
    timer.runNext();
    expect(timer.pendingDelays()).toEqual([]);
    releases.shift()?.(task());
    await flushMicrotasks();
    expect(timer.pendingDelays()).toEqual([1500]);
    timer.runNext();
    expect(maxActiveRequests).toBe(1);
    stop();
    releases.shift()?.(task());
    await flushMicrotasks();
  });

  test('stops and clears the task once after a missing response', async () => {
    const timer = createTimerHarness();
    const missingError = new Error('missing');
    let missingCalls = 0;
    startBookImportTaskPolling(createOperations({
      pollTask: async () => { throw missingError; },
      isMissingTaskError: (error) => error === missingError,
      onMissingTask: () => { missingCalls += 1; },
    }), { timer: timer.timer });

    timer.runNext();
    await flushMicrotasks();
    expect(missingCalls).toBe(1);
    expect(timer.pendingDelays()).toEqual([]);
  });

  test('resets consecutive errors after a successful response', async () => {
    const timer = createTimerHarness();
    const responses: Array<BookImportTask | Error> = [
      new Error('first'), new Error('second'), task(),
      new Error('third'), new Error('fourth'), new Error('fifth'),
    ];
    const errors: Array<{ message: string; exhausted: boolean }> = [];
    startBookImportTaskPolling(createOperations({
      pollTask: async () => {
        const response = responses.shift();
        if (response instanceof Error) throw response;
        if (!response) throw new Error('missing response');
        return response;
      },
      onPollingError: (error, exhausted) => errors.push({
        message: (error as Error).message,
        exhausted,
      }),
    }), { timer: timer.timer });

    for (let index = 0; index < 6; index += 1) {
      timer.runNext();
      await flushMicrotasks();
    }

    expect(errors).toEqual([
      { message: 'first', exhausted: false },
      { message: 'second', exhausted: false },
      { message: 'third', exhausted: false },
      { message: 'fourth', exhausted: false },
      { message: 'fifth', exhausted: true },
    ]);
    expect(timer.pendingDelays()).toEqual([]);
  });

  test('ignores an in-flight response after the owner stops', async () => {
    const timer = createTimerHarness();
    let resolveTask: ((value: BookImportTask) => void) | undefined;
    const projected: BookImportTask[] = [];
    const stop = startBookImportTaskPolling(createOperations({
      pollTask: () => new Promise((resolve) => { resolveTask = resolve; }),
      onTask: (value) => projected.push(value),
    }), { timer: timer.timer });

    timer.runNext();
    stop();
    resolveTask?.(task('completed'));
    await flushMicrotasks();
    expect(projected).toEqual([]);
    expect(timer.pendingDelays()).toEqual([]);
  });

  test('stops and reports a projection callback failure', async () => {
    const timer = createTimerHarness();
    const errors: Array<{ message: string; exhausted: boolean }> = [];
    startBookImportTaskPolling(createOperations({
      onTask: () => { throw new Error('projection failed'); },
      onPollingError: (error, exhausted) => errors.push({
        message: (error as Error).message,
        exhausted,
      }),
    }), { timer: timer.timer });

    timer.runNext();
    await flushMicrotasks();
    expect(errors).toEqual([{ message: 'projection failed', exhausted: true }]);
    expect(timer.pendingDelays()).toEqual([]);
  });
});
