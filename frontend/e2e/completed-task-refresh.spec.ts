import { expect, test } from '@playwright/test';

import {
  createCompletedTaskRefreshLock,
  createCompletedTaskRefreshMarker,
  createCompletedTaskRefreshRegistration,
  createCompletedTaskRefreshRetryScheduler,
  runCompletedTaskRefresh,
  selectLatestCompletedTaskRefreshSignature,
} from '../src/features/background-tasks/completedTaskRefresh';

test.describe('completed background task refresh', () => {
  test('tracks handled tasks with a scoped storage key', () => {
    const values = new Map<string, string>();
    const marker = createCompletedTaskRefreshMarker('refresh:chapters:', () => ({
      getItem: (key) => values.get(key) ?? null,
      setItem: (key, value) => values.set(key, value),
    }));

    expect(marker.hasBeenHandled('task-1')).toBe(false);
    marker.markHandled('task-1');
    expect(marker.hasBeenHandled('task-1')).toBe(true);
    expect(values).toEqual(new Map([['refresh:chapters:task-1', '1']]));
  });

  test('fails open when completion storage is unavailable', () => {
    const marker = createCompletedTaskRefreshMarker('refresh:chapters:', () => {
      throw new Error('storage unavailable');
    });

    expect(marker.hasBeenHandled('task-1')).toBe(false);
    expect(() => marker.markHandled('task-1')).not.toThrow();
  });

  test('locks each task until it is explicitly released', () => {
    const lock = createCompletedTaskRefreshLock();

    expect(lock.acquire('')).toBe(false);
    expect(lock.acquire('task-1')).toBe(true);
    expect(lock.acquire('task-1')).toBe(false);
    expect(lock.acquire('task-2')).toBe(true);
    lock.release('task-1');
    expect(lock.acquire('task-1')).toBe(true);
  });

  test('selects the latest matching unhandled completed task in the project', () => {
    const handled = new Set(['handled-task']);
    const signature = selectLatestCompletedTaskRefreshSignature({
      tasks: {
        old: {
          taskId: 'old-task', projectId: 'project-1', taskType: 'generate', status: 'completed', updatedAt: 10,
        },
        latest: {
          taskId: 'latest-task', projectId: 'project-1', taskType: 'generate', status: 'completed', updatedAt: 20, completedAt: 30,
        },
        handled: {
          taskId: 'handled-task', projectId: 'project-1', taskType: 'generate', status: 'completed', updatedAt: 40,
        },
        running: {
          taskId: 'running-task', projectId: 'project-1', taskType: 'generate', status: 'running', updatedAt: 50,
        },
        otherProject: {
          taskId: 'other-project-task', projectId: 'project-2', taskType: 'generate', status: 'completed', updatedAt: 60,
        },
        otherType: {
          taskId: 'other-type-task', projectId: 'project-1', taskType: 'analyze', status: 'completed', updatedAt: 70,
        },
      },
      projectId: 'project-1',
      marker: { hasBeenHandled: (taskId) => handled.has(taskId) },
      matchesTask: (task) => task.taskType === 'generate',
    });

    expect(signature).toBe('latest-task:30');
  });

  test('supports task-specific signature parts and an absent project', () => {
    const tasks = {
      chapter: {
        taskId: 'chapter-task',
        projectId: 'project-1',
        taskType: 'chapter',
        status: 'completed',
        updatedAt: 20,
        checkpoint: { chapter_id: 'chapter-1' },
      },
    };
    const options = {
      tasks,
      marker: { hasBeenHandled: () => false },
      matchesTask: (task: (typeof tasks)[string]) => task.taskType === 'chapter',
      signatureParts: (task: (typeof tasks)[string]) => [task.checkpoint.chapter_id],
    };

    expect(selectLatestCompletedTaskRefreshSignature({ ...options, projectId: null })).toBe('');
    expect(selectLatestCompletedTaskRefreshSignature({ ...options, projectId: 'project-1' }))
      .toBe('chapter-task:chapter-1:20');
  });

  test('keeps task matching, signatures, and marker scope in one registration', () => {
    const values = new Map<string, string>();
    const registration = createCompletedTaskRefreshRegistration(
      'refresh:registered:',
      (task: {
        taskId: string;
        projectId?: string;
        status: string;
        updatedAt: number;
        completedAt?: number;
        taskType: string;
        checkpoint?: Record<string, unknown>;
      }) => task.taskType === 'chapter',
      (task) => [String(task.checkpoint?.chapter_id ?? '')],
      () => ({
        getItem: (key) => values.get(key) ?? null,
        setItem: (key, value) => values.set(key, value),
      }),
    );

    const tasks = {
      target: {
        taskId: 'target-task',
        projectId: 'project-1',
        taskType: 'chapter',
        status: 'completed',
        updatedAt: 20,
        completedAt: 30,
        checkpoint: { chapter_id: 'chapter-1' },
      },
      ignored: {
        taskId: 'ignored-task',
        projectId: 'project-1',
        taskType: 'outline',
        status: 'completed',
        updatedAt: 40,
      },
    };

    expect(registration.selectSignature(tasks, 'project-1')).toBe('target-task:chapter-1:30');
    registration.marker.markHandled('target-task');
    expect(values).toEqual(new Map([['refresh:registered:target-task', '1']]));
    expect(registration.selectSignature(tasks, 'project-1')).toBe('');
  });

  test('debounces retry scheduling and supports explicit cancellation', () => {
    let nextTimerId = 0;
    let retryCount = 0;
    const pending = new Map<number, () => void>();
    const cleared: number[] = [];
    const scheduler = createCompletedTaskRefreshRetryScheduler(
      2000,
      () => {
        retryCount += 1;
      },
      {
        setTimeout: (callback) => {
          const timerId = nextTimerId;
          nextTimerId += 1;
          pending.set(timerId, callback);
          return timerId;
        },
        clearTimeout: (timerId) => {
          cleared.push(timerId);
          pending.delete(timerId);
        },
      },
    );

    scheduler.schedule();
    scheduler.schedule();
    expect(cleared).toEqual([0]);
    expect(pending.has(0)).toBe(false);
    expect(pending.has(1)).toBe(true);

    pending.get(1)?.();
    expect(retryCount).toBe(1);

    scheduler.schedule();
    scheduler.cancel();
    expect(cleared).toEqual([0, 2]);
    expect(pending.size).toBe(1);
  });

  test('marks the task handled only after refresh succeeds', async () => {
    const calls: string[] = [];

    const succeeded = await runCompletedTaskRefresh({
      refresh: async () => {
        calls.push('refresh');
      },
      markHandled: () => calls.push('handled'),
      scheduleRetry: () => calls.push('retry'),
      onError: () => calls.push('error'),
    });

    expect(succeeded).toBe(true);
    expect(calls).toEqual(['refresh', 'handled']);
  });

  test('schedules retry without marking handled when refresh fails', async () => {
    const calls: string[] = [];
    const refreshError = new Error('refresh failed');
    let capturedError: unknown;

    const succeeded = await runCompletedTaskRefresh({
      refresh: async () => {
        calls.push('refresh');
        throw refreshError;
      },
      markHandled: () => calls.push('handled'),
      scheduleRetry: () => calls.push('retry'),
      onError: (error) => {
        calls.push('error');
        capturedError = error;
      },
    });

    expect(succeeded).toBe(false);
    expect(capturedError).toBe(refreshError);
    expect(calls).toEqual(['refresh', 'error', 'retry']);
  });
});
