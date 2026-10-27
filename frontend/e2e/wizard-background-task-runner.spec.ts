import { expect, test } from '@playwright/test';

import {
  createBackgroundTaskPollingRunner,
  type WizardBackgroundTaskClient,
} from '../src/services/modules/wizardBackgroundPollingRunner';
import type { BackgroundTaskStatus } from '../src/services/modules/backgroundTaskTypes';

const buildTask = (
  overrides: Partial<BackgroundTaskStatus> = {},
): BackgroundTaskStatus => ({
  task_id: 'wizard-task-1',
  task_type: 'wizard_world_building',
  project_id: 'project-1',
  status: 'completed',
  progress: 100,
  message: 'completed',
  result: { world: 'ready' },
  ...overrides,
});

const flushMicrotasks = async () => {
  for (let index = 0; index < 6; index += 1) {
    await Promise.resolve();
  }
};

const withTimerStub = async (operation: () => Promise<void>) => {
  const originalWindow = globalThis.window;
  const pendingTimers = new Map<number, () => void>();
  let nextTimerId = 0;
  Object.defineProperty(globalThis, 'window', {
    configurable: true,
    value: {
      setTimeout: (callback: () => void) => {
        nextTimerId += 1;
        pendingTimers.set(nextTimerId, callback);
        return nextTimerId;
      },
      clearTimeout: (timerId: number) => pendingTimers.delete(timerId),
    },
  });

  try {
    await operation();
    expect(pendingTimers.size).toBe(0);
  } finally {
    Object.defineProperty(globalThis, 'window', {
      configurable: true,
      value: originalWindow,
    });
  }
};

test.describe('wizard background task polling runner', () => {
  test('uses the injected task client for create, stream and status calls', async () => {
    await withTimerStub(async () => {
      const calls: string[] = [];
      let streamStopped = false;
      const client: WizardBackgroundTaskClient = {
        createTask: async (request) => {
          calls.push(`create:${request.task_type}:${request.project_id}`);
          return buildTask({ status: 'running', progress: 0, result: undefined });
        },
        subscribeTaskStream: (taskId) => {
          calls.push(`stream:${taskId}`);
          return () => {
            streamStopped = true;
          };
        },
        getTaskStatus: async (taskId) => {
          calls.push(`status:${taskId}`);
          return buildTask();
        },
      };
      const onResult: unknown[] = [];
      const runner = createBackgroundTaskPollingRunner(client);

      const result = await runner<{ world: string }>(
        'wizard_world_building',
        'project-1',
        { prompt: 'build' },
        {
          onChunk: () => undefined,
          onResult: (value) => onResult.push(value),
        },
      );

      expect(result).toEqual({ world: 'ready' });
      expect(onResult).toEqual([{ world: 'ready' }]);
      expect(calls).toEqual([
        'create:wizard_world_building:project-1',
        'stream:wizard-task-1',
        'status:wizard-task-1',
      ]);
      expect(streamStopped).toBe(true);
    });
  });

  test('preserves cancellation semantics through the injected task client', async () => {
    await withTimerStub(async () => {
      const cancelledMessages: string[] = [];
      const client: WizardBackgroundTaskClient = {
        createTask: async () => buildTask({ status: 'running', result: undefined }),
        subscribeTaskStream: () => () => undefined,
        getTaskStatus: async () => buildTask({
          status: 'cancelled',
          message: 'cancelled by user',
          result: undefined,
        }),
      };
      const runner = createBackgroundTaskPollingRunner(client);

      const operation = runner(
        'wizard_world_building',
        'project-1',
        {},
        { onCancelled: (message) => cancelledMessages.push(message) },
      );

      await expect(operation).rejects.toMatchObject({
        name: 'TaskCancelledError',
        code: 'TASK_CANCELLED',
        message: 'cancelled by user',
      });
      expect(cancelledMessages).toEqual(['cancelled by user']);
    });
  });

  test('waits for a slow status request before scheduling the next poll', async () => {
    const originalWindow = globalThis.window;
    const scheduled: Array<() => void> = [];
    Object.defineProperty(globalThis, 'window', {
      configurable: true,
      value: {
        setTimeout: (callback: () => void) => {
          scheduled.push(callback);
          return scheduled.length;
        },
        clearTimeout: () => undefined,
      },
    });

    try {
      const releases: Array<(task: BackgroundTaskStatus) => void> = [];
      let activeRequests = 0;
      let maxActiveRequests = 0;
      let statusCalls = 0;
      let streamStopCount = 0;
      const client: WizardBackgroundTaskClient = {
        createTask: async () => buildTask({ status: 'running', result: undefined }),
        subscribeTaskStream: () => () => {
          streamStopCount += 1;
        },
        getTaskStatus: async () => {
          statusCalls += 1;
          activeRequests += 1;
          maxActiveRequests = Math.max(maxActiveRequests, activeRequests);
          const task = await new Promise<BackgroundTaskStatus>((resolve) => releases.push(resolve));
          activeRequests -= 1;
          return task;
        },
      };
      const runner = createBackgroundTaskPollingRunner(client);
      const operation = runner<{ world: string }>(
        'wizard_world_building',
        'project-1',
        {},
        { onChunk: () => undefined },
      );

      await flushMicrotasks();
      expect(statusCalls).toBe(1);
      expect(scheduled).toHaveLength(0);

      releases.shift()?.(buildTask({ status: 'running', result: undefined }));
      await flushMicrotasks();
      expect(scheduled).toHaveLength(1);

      scheduled.shift()?.();
      await flushMicrotasks();
      expect(statusCalls).toBe(2);
      expect(maxActiveRequests).toBe(1);

      releases.shift()?.(buildTask());
      await expect(operation).resolves.toEqual({ world: 'ready' });
      expect(scheduled).toHaveLength(0);
      expect(streamStopCount).toBe(1);
    } finally {
      Object.defineProperty(globalThis, 'window', {
        configurable: true,
        value: originalWindow,
      });
    }
  });

  test('rejects instead of hanging when a terminal callback throws', async () => {
    await withTimerStub(async () => {
      let streamStopCount = 0;
      const client: WizardBackgroundTaskClient = {
        createTask: async () => buildTask({ status: 'running', result: undefined }),
        subscribeTaskStream: () => () => {
          streamStopCount += 1;
        },
        getTaskStatus: async () => buildTask(),
      };
      const runner = createBackgroundTaskPollingRunner(client);

      await expect(runner(
        'wizard_world_building',
        'project-1',
        {},
        {
          onChunk: () => undefined,
          onComplete: () => {
            throw new Error('completion callback failed');
          },
        },
      )).rejects.toThrow('completion callback failed');
      expect(streamStopCount).toBe(1);
    });
  });

  test('rejects with an error callback failure and closes the stream once', async () => {
    await withTimerStub(async () => {
      let streamStopCount = 0;
      const client: WizardBackgroundTaskClient = {
        createTask: async () => buildTask({ status: 'running', result: undefined }),
        subscribeTaskStream: () => () => {
          streamStopCount += 1;
        },
        getTaskStatus: async () => {
          throw new Error('transport failed');
        },
      };
      const runner = createBackgroundTaskPollingRunner(client);

      await expect(runner(
        'wizard_world_building',
        'project-1',
        {},
        {
          onChunk: () => undefined,
          onError: () => {
            throw new Error('error callback failed');
          },
        },
      )).rejects.toThrow('error callback failed');
      expect(streamStopCount).toBe(1);
    });
  });
});
