import { expect, test } from '@playwright/test';

import {
  startBackgroundTaskPolling,
  waitForBackgroundTaskCompletion,
  type PollableBackgroundTask,
} from '../src/utils/taskPolling';
import type { SerialPollingTimer } from '../src/utils/serialPolling';

const flushMicrotasks = async () => {
  await Promise.resolve();
  await Promise.resolve();
  await Promise.resolve();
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

const task = (
  status: PollableBackgroundTask['status'],
  overrides: Partial<PollableBackgroundTask> = {},
): PollableBackgroundTask => ({
  task_id: 'task-1',
  status,
  progress: 50,
  message: status,
  ...overrides,
});

test.describe('background task completion polling', () => {
  test('projects progress and resolves a completed result', async () => {
    const timer = createTimerHarness();
    const events: string[] = [];
    const completion = waitForBackgroundTaskCompletion(task('pending'), {
      pollTask: async () => task('completed', { result: { value: 42 } }),
      timer: timer.timer,
      sseOptions: {
        onTaskCreated: (taskId) => events.push(`created:${taskId}`),
        onProgress: (_message, progress, status) => events.push(`progress:${progress}:${status}`),
        onResult: (result) => events.push(`result:${(result as { value: number }).value}`),
        onComplete: () => events.push('complete'),
      },
    });

    await expect(completion).resolves.toEqual({ value: 42 });
    expect(events).toEqual([
      'created:task-1',
      'progress:50:pending',
      'progress:50:completed',
      'result:42',
      'complete',
    ]);
    expect(timer.pendingCount()).toBe(0);
  });

  test('resolves true when a completed task has no result', async () => {
    const completion = waitForBackgroundTaskCompletion(task('pending'), {
      pollTask: async () => task('completed'),
      timer: createTimerHarness().timer,
    });

    await expect(completion).resolves.toBe(true);
  });

  test('rejects failed and cancelled tasks with their public error semantics', async () => {
    const failed = waitForBackgroundTaskCompletion(task('pending'), {
      pollTask: async () => task('failed', { error: 'provider_failed' }),
      timer: createTimerHarness().timer,
    });
    await expect(failed).rejects.toThrow('provider_failed');

    const cancelled = waitForBackgroundTaskCompletion(task('pending'), {
      pollTask: async () => task('cancelled', { message: '用户取消' }),
      timer: createTimerHarness().timer,
    });
    const cancelledError = await cancelled.catch((error: unknown) => error as Error & { code?: string });
    expect(cancelledError.name).toBe('TaskCancelledError');
    expect(cancelledError.code).toBe('TASK_CANCELLED');
    expect(cancelledError.message).toBe('用户取消');
  });

  test('resets transport error count after a successful status response', async () => {
    const timer = createTimerHarness();
    const responses: Array<PollableBackgroundTask | Error> = [
      new Error('first'),
      new Error('second'),
      task('running'),
      new Error('third'),
      new Error('fourth'),
      new Error('fifth'),
    ];
    const completion = waitForBackgroundTaskCompletion(task('pending'), {
      pollTask: async () => {
        const response = responses.shift();
        if (response instanceof Error) throw response;
        if (!response) throw new Error('missing response');
        return response;
      },
      pollIntervalMs: 1000,
      timer: timer.timer,
    });

    for (let index = 0; index < 5; index += 1) {
      await flushMicrotasks();
      expect(timer.pendingCount()).toBe(1);
      timer.runNext();
    }

    await expect(completion).rejects.toThrow('fifth');
    expect(timer.pendingCount()).toBe(0);
  });

  test('rejects instead of hanging when a completion callback throws', async () => {
    const completion = waitForBackgroundTaskCompletion(task('pending'), {
      pollTask: async () => task('completed', { result: { value: 1 } }),
      timer: createTimerHarness().timer,
      sseOptions: {
        onComplete: () => {
          throw new Error('completion callback failed');
        },
      },
    });

    await expect(completion).rejects.toThrow('completion callback failed');
  });

  test('rejects with an error callback failure instead of hanging', async () => {
    const completion = waitForBackgroundTaskCompletion(task('pending'), {
      pollTask: async () => task('failed', { error: 'task failed' }),
      timer: createTimerHarness().timer,
      sseOptions: {
        onError: () => {
          throw new Error('error callback failed');
        },
      },
    });

    await expect(completion).rejects.toThrow('error callback failed');
  });
});

test.describe('background task stop-handle polling', () => {
  test('routes terminal states to the matching callback and stops', async () => {
    for (const status of ['completed', 'failed', 'cancelled'] as const) {
      const timer = createTimerHarness();
      const events: string[] = [];
      startBackgroundTaskPolling('task-1', {
        pollTask: async () => task(status),
        timer: timer.timer,
        onTask: (latestTask) => events.push(`task:${latestTask.status}`),
        onCompleted: () => events.push('completed'),
        onFailed: () => events.push('failed'),
        onCancelled: () => events.push('cancelled'),
      });
      await flushMicrotasks();

      expect(events).toEqual([`task:${status}`, status]);
      expect(timer.pendingCount()).toBe(0);
    }
  });

  test('ignores an in-flight response after stop', async () => {
    const timer = createTimerHarness();
    let resolveTask: ((value: PollableBackgroundTask) => void) | undefined;
    const tasks: PollableBackgroundTask[] = [];
    const stop = startBackgroundTaskPolling('task-1', {
      pollTask: () => new Promise((resolve) => {
        resolveTask = resolve;
      }),
      timer: timer.timer,
      onTask: (latestTask) => tasks.push(latestTask),
    });

    stop();
    resolveTask?.(task('completed'));
    await flushMicrotasks();

    expect(tasks).toEqual([]);
    expect(timer.pendingCount()).toBe(0);
  });

  test('stops and reports a consumer callback failure once', async () => {
    const timer = createTimerHarness();
    const errors: unknown[] = [];
    startBackgroundTaskPolling('task-1', {
      pollTask: async () => task('running'),
      timer: timer.timer,
      onTask: () => {
        throw new Error('projection failed');
      },
      onPollingError: (error) => errors.push(error),
    });
    await flushMicrotasks();

    expect(errors).toHaveLength(1);
    expect((errors[0] as Error).message).toBe('projection failed');
    expect(timer.pendingCount()).toBe(0);
  });

  test('stops the shared runtime when the initial poll throws synchronously', async () => {
    const timer = createTimerHarness();
    const errors: unknown[] = [];
    startBackgroundTaskPolling('task-1', {
      pollTask: () => {
        throw new Error('synchronous failure');
      },
      maxConsecutiveErrors: 1,
      timer: timer.timer,
      onPollingError: (error) => errors.push(error),
    });
    await flushMicrotasks();

    expect(errors).toHaveLength(1);
    expect((errors[0] as Error).message).toBe('synchronous failure');
    expect(timer.pendingCount()).toBe(0);
  });
});
