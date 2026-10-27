import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';

import {
  createRestorableBackgroundTaskPollingRuntime,
  type LocalRestorableBackgroundTask,
  type RestorableBackgroundTaskCandidate,
} from '../src/features/background-tasks/restorablePollingRuntime';

interface TestTask extends RestorableBackgroundTaskCandidate {
  task_type: string;
}

const task = (
  taskId: string,
  updatedAt: string,
  taskType = 'matching',
): TestTask => ({
  task_id: taskId,
  task_type: taskType,
  progress: 25,
  message: `restore ${taskId}`,
  updated_at: updatedAt,
});

test.describe('restorable background task polling runtime', () => {
  test('keeps restore and polling coordination free of default infrastructure', async () => {
    const source = await readFile(
      new URL('../src/features/background-tasks/restorablePollingRuntime.ts', import.meta.url),
      'utf8',
    );

    expect(source).not.toMatch(/from ['"]react['"]/);
    expect(source).not.toMatch(/trackedClient/);
    expect(source).not.toMatch(/services\//);
    expect(source).not.toMatch(/useBackgroundTaskStore/);
    expect(source).not.toMatch(/\bwindow\b/);
    expect(source).not.toMatch(/\bconsole\b/);
  });

  test('restores the newest matching remote task and starts one polling session', async () => {
    const events: string[] = [];
    const runtime = createRestorableBackgroundTaskPollingRuntime<TestTask>({
      listActiveTasks: async () => [
        task('older', '2026-08-12T10:00:00Z'),
        task('ignored', '2026-08-12T12:00:00Z', 'other'),
        task('newer', '2026-08-12T11:00:00Z'),
      ],
      getLocalActiveTask: () => null,
      isMatchingTask: (candidate) => candidate.task_type === 'matching',
      onRestoreTask: (payload) => events.push(`restore:${payload.taskId}:${payload.progress}`),
      removeLocalTask: (taskId) => events.push(`remove:${taskId}`),
      startPolling: (taskId) => {
        events.push(`poll:${taskId}`);
        return () => events.push(`stop:${taskId}`);
      },
      reportRestoreError: (error) => events.push(`error:${String(error)}`),
    });

    await runtime.synchronize({
      projectId: 'project-a',
      canRestore: true,
      restoreListLimit: 20,
    });

    expect(events).toEqual(['restore:newer:25', 'poll:newer']);
    expect(runtime.currentTaskIdRef.current).toBe('newer');
  });

  test('deduplicates repeated synchronization while one scope request is in flight', async () => {
    const events: string[] = [];
    let requestCount = 0;
    let resolveTasks: ((tasks: TestTask[]) => void) | undefined;
    const tasks = new Promise<TestTask[]>((resolve) => {
      resolveTasks = resolve;
    });
    const runtime = createRestorableBackgroundTaskPollingRuntime<TestTask>({
      listActiveTasks: () => {
        requestCount += 1;
        return tasks;
      },
      getLocalActiveTask: () => null,
      isMatchingTask: () => true,
      onRestoreTask: (payload) => events.push(`restore:${payload.taskId}`),
      removeLocalTask: () => undefined,
      startPolling: (taskId) => {
        events.push(`poll:${taskId}`);
        return () => undefined;
      },
      reportRestoreError: () => undefined,
    });

    const first = runtime.synchronize({
      projectId: 'project-a', canRestore: true, restoreListLimit: 20,
    });
    const second = runtime.synchronize({
      projectId: 'project-a', canRestore: true, restoreListLimit: 20,
    });
    resolveTasks?.([task('task-a', '2026-08-12T10:00:00Z')]);
    await Promise.all([first, second]);

    expect(requestCount).toBe(1);
    expect(events).toEqual(['restore:task-a', 'poll:task-a']);
  });

  test('does not reuse or apply an old request after an A-B-A scope transition', async () => {
    const events: string[] = [];
    const resolvers: Array<(tasks: TestTask[]) => void> = [];
    const requestedProjects: string[] = [];
    const runtime = createRestorableBackgroundTaskPollingRuntime<TestTask>({
      listActiveTasks: (projectId) => {
        requestedProjects.push(projectId);
        return new Promise<TestTask[]>((resolve) => resolvers.push(resolve));
      },
      getLocalActiveTask: () => null,
      isMatchingTask: () => true,
      onRestoreTask: (payload) => events.push(`restore:${payload.taskId}`),
      removeLocalTask: () => undefined,
      startPolling: (taskId) => {
        events.push(`poll:${taskId}`);
        return () => events.push(`stop:${taskId}`);
      },
      reportRestoreError: () => undefined,
    });

    const firstA = runtime.synchronize({
      projectId: 'project-a', canRestore: true, restoreListLimit: 20,
    });
    const projectB = runtime.synchronize({
      projectId: 'project-b', canRestore: true, restoreListLimit: 20,
    });
    const secondA = runtime.synchronize({
      projectId: 'project-a', canRestore: true, restoreListLimit: 20,
    });

    expect(requestedProjects).toEqual(['project-a', 'project-b', 'project-a']);
    resolvers[0]?.([task('old-a', '2026-08-12T10:00:00Z')]);
    resolvers[1]?.([task('task-b', '2026-08-12T10:00:00Z')]);
    resolvers[2]?.([task('new-a', '2026-08-12T11:00:00Z')]);
    await Promise.all([firstA, projectB, secondA]);

    expect(events).toEqual(['restore:new-a', 'poll:new-a']);
    expect(runtime.currentTaskIdRef.current).toBe('new-a');
  });

  test('removes a stale local task after a successful empty remote response', async () => {
    const removed: string[] = [];
    const localTask: LocalRestorableBackgroundTask = {
      taskId: 'stale-local',
      progress: 50,
      message: 'stale',
    };
    const runtime = createRestorableBackgroundTaskPollingRuntime<TestTask>({
      listActiveTasks: async () => [],
      getLocalActiveTask: () => localTask,
      isMatchingTask: () => true,
      onRestoreTask: () => undefined,
      removeLocalTask: (taskId) => removed.push(taskId),
      startPolling: () => () => undefined,
      reportRestoreError: () => undefined,
    });

    await runtime.synchronize({
      projectId: 'project-a', canRestore: true, restoreListLimit: 20,
    });

    expect(removed).toEqual(['stale-local']);
    expect(runtime.currentTaskIdRef.current).toBeNull();
  });

  test('falls back to the local task only when the remote restore request fails', async () => {
    const events: string[] = [];
    const runtime = createRestorableBackgroundTaskPollingRuntime<TestTask>({
      listActiveTasks: async () => {
        throw new Error('remote unavailable');
      },
      getLocalActiveTask: () => ({
        taskId: 'local-task', progress: 40, message: 'local fallback',
      }),
      isMatchingTask: () => true,
      onRestoreTask: (payload) => events.push(`restore:${payload.taskId}`),
      removeLocalTask: () => undefined,
      startPolling: (taskId) => {
        events.push(`poll:${taskId}`);
        return () => undefined;
      },
      reportRestoreError: (error) => events.push(`error:${(error as Error).message}`),
    });

    await runtime.synchronize({
      projectId: 'project-a', canRestore: true, restoreListLimit: 20,
    });

    expect(events).toEqual([
      'error:remote unavailable',
      'restore:local-task',
      'poll:local-task',
    ]);
  });

  test('stops the old polling session and clears its task when the scope changes', async () => {
    const events: string[] = [];
    const runtime = createRestorableBackgroundTaskPollingRuntime<TestTask>({
      listActiveTasks: async (projectId) => (
        projectId === 'project-a'
          ? [task('task-a', '2026-08-12T10:00:00Z')]
          : []
      ),
      getLocalActiveTask: () => null,
      isMatchingTask: () => true,
      onRestoreTask: (payload) => events.push(`restore:${payload.taskId}`),
      removeLocalTask: () => undefined,
      startPolling: (taskId) => () => events.push(`stop:${taskId}`),
      reportRestoreError: () => undefined,
    });

    await runtime.synchronize({
      projectId: 'project-a', canRestore: true, restoreListLimit: 20,
    });
    await runtime.synchronize({
      projectId: 'project-b', canRestore: false, restoreListLimit: 20,
    });

    expect(events).toEqual(['restore:task-a', 'stop:task-a']);
    expect(runtime.currentTaskIdRef.current).toBeNull();
  });

  test('replaces an existing polling session when a new task starts manually', () => {
    const events: string[] = [];
    const runtime = createRestorableBackgroundTaskPollingRuntime<TestTask>({
      listActiveTasks: async () => [],
      getLocalActiveTask: () => null,
      isMatchingTask: () => true,
      onRestoreTask: () => undefined,
      removeLocalTask: () => undefined,
      startPolling: (taskId) => {
        events.push(`poll:${taskId}`);
        return () => events.push(`stop:${taskId}`);
      },
      reportRestoreError: () => undefined,
    });

    runtime.startTaskPolling('task-a');
    runtime.startTaskPolling('task-b');

    expect(events).toEqual(['poll:task-a', 'stop:task-a', 'poll:task-b']);
    expect(runtime.currentTaskIdRef.current).toBe('task-b');
  });

  test('dispose stops polling and prevents an in-flight restore from applying', async () => {
    const events: string[] = [];
    let resolveTasks: ((tasks: TestTask[]) => void) | undefined;
    const tasks = new Promise<TestTask[]>((resolve) => {
      resolveTasks = resolve;
    });
    const runtime = createRestorableBackgroundTaskPollingRuntime<TestTask>({
      listActiveTasks: () => tasks,
      getLocalActiveTask: () => null,
      isMatchingTask: () => true,
      onRestoreTask: (payload) => events.push(`restore:${payload.taskId}`),
      removeLocalTask: () => undefined,
      startPolling: (taskId) => {
        events.push(`poll:${taskId}`);
        return () => events.push(`stop:${taskId}`);
      },
      reportRestoreError: () => undefined,
    });

    runtime.startTaskPolling('manual-task');
    const restore = runtime.synchronize({
      projectId: 'project-a', canRestore: true, restoreListLimit: 20,
    });
    runtime.dispose();
    resolveTasks?.([task('late-task', '2026-08-12T10:00:00Z')]);
    await restore;

    expect(events).toEqual(['poll:manual-task', 'stop:manual-task']);
    expect(runtime.currentTaskIdRef.current).toBeNull();
  });
});
