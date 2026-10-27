import { expect, test } from '@playwright/test';

import {
  createCompletedTaskReplayStorage,
  OUTLINE_TASK_REPLAY_REQUEST_KEY_PREFIX,
  requestCompletedTaskReplay,
  selectCompletedTaskReplaySignature,
  WORLD_TASK_REPLAY_REQUEST_KEY_PREFIX,
} from '../src/features/background-tasks/taskReplay';

const createMemoryStorage = () => {
  const values = new Map<string, string>();
  return {
    values,
    storage: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
      removeItem: (key: string) => values.delete(key),
    },
  };
};

test.describe('completed background task replay', () => {
  test('scopes handled and requested task keys independently', () => {
    const memory = createMemoryStorage();
    const storage = createCompletedTaskReplayStorage({
      handledKeyPrefix: 'replay:outline:',
      requestedTaskKeyPrefix: 'open:outline:',
      getStorage: () => memory.storage,
    });

    expect(storage.hasBeenHandled('task-1')).toBe(false);
    storage.markHandled('task-1');
    memory.values.set('open:outline:project-1', 'task-2');

    expect(storage.hasBeenHandled('task-1')).toBe(true);
    expect(storage.getRequestedTaskId('project-1')).toBe('task-2');
    storage.clearRequestedTaskId('project-1');
    expect(storage.getRequestedTaskId('project-1')).toBeNull();
  });

  test('fails open when session storage is unavailable', () => {
    const storage = createCompletedTaskReplayStorage({
      handledKeyPrefix: 'replay:outline:',
      requestedTaskKeyPrefix: 'open:outline:',
      getStorage: () => {
        throw new Error('storage unavailable');
      },
    });

    expect(storage.hasBeenHandled('task-1')).toBe(false);
    expect(storage.getRequestedTaskId('project-1')).toBeNull();
    expect(() => storage.markHandled('task-1')).not.toThrow();
    expect(() => storage.clearRequestedTaskId('project-1')).not.toThrow();
  });

  test('writes replay requests only for supported completed task results', () => {
    const memory = createMemoryStorage();
    const getStorage = () => memory.storage;

    expect(requestCompletedTaskReplay({
      taskId: 'world-task',
      taskType: 'world_regenerate',
      projectId: 'project-1',
      status: 'completed',
      result: {},
    }, getStorage)).toBe(true);
    expect(requestCompletedTaskReplay({
      taskId: 'outline-task',
      taskType: 'outline_batch_expand',
      projectId: 'project-1',
      status: 'completed',
      result: {},
    }, getStorage)).toBe(true);

    expect(memory.values.get(`${WORLD_TASK_REPLAY_REQUEST_KEY_PREFIX}project-1`))
      .toBe('world-task');
    expect(memory.values.get(`${OUTLINE_TASK_REPLAY_REQUEST_KEY_PREFIX}project-1`))
      .toBe('outline-task');

    expect(requestCompletedTaskReplay({
      taskId: 'running-task',
      taskType: 'world_regenerate',
      projectId: 'project-1',
      status: 'running',
      result: {},
    }, getStorage)).toBe(false);
    expect(requestCompletedTaskReplay({
      taskId: 'unsupported-task',
      taskType: 'outline_generate',
      projectId: 'project-1',
      status: 'completed',
      result: {},
    }, getStorage)).toBe(false);
  });

  test('does not block navigation when replay request storage fails', () => {
    expect(requestCompletedTaskReplay({
      taskId: 'world-task',
      taskType: 'world_regenerate',
      projectId: 'project-1',
      status: 'completed',
      result: {},
    }, () => {
      throw new Error('storage unavailable');
    })).toBe(false);
  });

  test('selects the latest matching unhandled completed result', () => {
    const memory = createMemoryStorage();
    const storage = createCompletedTaskReplayStorage({
      handledKeyPrefix: 'replay:world:',
      requestedTaskKeyPrefix: 'open:world:',
      getStorage: () => memory.storage,
    });
    storage.markHandled('handled-task');

    const signature = selectCompletedTaskReplaySignature({
      tasks: {
        old: {
          taskId: 'old-task', taskType: 'world', projectId: 'project-1', status: 'completed', result: {}, updatedAt: 10,
        },
        latest: {
          taskId: 'latest-task', taskType: 'world', projectId: 'project-1', status: 'completed', result: {}, updatedAt: 20, completedAt: 30,
        },
        handled: {
          taskId: 'handled-task', taskType: 'world', projectId: 'project-1', status: 'completed', result: {}, updatedAt: 40,
        },
        noResult: {
          taskId: 'no-result', taskType: 'world', projectId: 'project-1', status: 'completed', result: null, updatedAt: 50,
        },
        otherProject: {
          taskId: 'other-project', taskType: 'world', projectId: 'project-2', status: 'completed', result: {}, updatedAt: 60,
        },
      },
      projectId: 'project-1',
      storage,
      matchesTask: (task) => task.taskType === 'world',
    });

    expect(signature).toBe('latest-task:latest:30');
  });

  test('gives an explicitly requested result priority and preserves signature parts', () => {
    const memory = createMemoryStorage();
    const storage = createCompletedTaskReplayStorage({
      handledKeyPrefix: 'replay:outline:',
      requestedTaskKeyPrefix: 'open:outline:',
      getStorage: () => memory.storage,
    });
    storage.markHandled('requested-task');
    memory.values.set('open:outline:project-1', 'requested-task');
    const tasks = {
      requested: {
        taskId: 'requested-task', taskType: 'outline_expand', projectId: 'project-1', status: 'completed', result: {}, updatedAt: 10,
      },
      newer: {
        taskId: 'newer-task', taskType: 'outline_expand', projectId: 'project-1', status: 'completed', result: {}, updatedAt: 20,
      },
    };

    expect(selectCompletedTaskReplaySignature({
      tasks,
      projectId: 'project-1',
      storage,
      matchesTask: () => true,
      signatureParts: (task) => [task.taskType],
    })).toBe('requested-task:requested:outline_expand:10');

    memory.values.set('open:outline:project-1', 'missing-task');
    expect(selectCompletedTaskReplaySignature({
      tasks,
      projectId: 'project-1',
      storage,
      matchesTask: () => true,
    })).toBe('');
  });
});
