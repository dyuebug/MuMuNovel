import { expect, test } from '@playwright/test';

import type {
  BackgroundTaskListResponse,
  BackgroundTaskStatus,
} from '../src/services/modules/backgroundTaskTypes';
import {
  createTrackedBackgroundTaskApi,
  type BackgroundTaskTransport,
  type BackgroundTaskTrackingOperations,
} from '../src/features/background-tasks/trackedClientFactory';

const buildStatus = (
  taskId: string,
  overrides: Partial<BackgroundTaskStatus> = {},
): BackgroundTaskStatus => ({
  task_id: taskId,
  task_type: 'character_generate',
  project_id: 'project-1',
  status: 'running',
  progress: 25,
  message: 'running',
  ...overrides,
});

const unimplemented = async (): Promise<never> => {
  throw new Error('unexpected transport call');
};

const buildHarness = (overrides: Partial<BackgroundTaskTransport>) => {
  const synced: string[] = [];
  const removed: string[] = [];
  const tracking: BackgroundTaskTrackingOperations = {
    removeTask: (taskId) => removed.push(taskId),
    syncList: (response) => {
      synced.push(...response.items.map((item) => item.task_id));
      return response;
    },
    syncTask: (status) => {
      synced.push(status.task_id);
      return status;
    },
  };
  const transport: BackgroundTaskTransport = {
    subscribeTaskStream: () => () => undefined,
    createTask: unimplemented,
    createConfirmedAutopilotWorkflowTransition: unimplemented,
    getTaskStatus: unimplemented,
    listTasks: unimplemented,
    updateWorkflowState: unimplemented,
    cancelTask: unimplemented,
    ...overrides,
  };
  return {
    api: createTrackedBackgroundTaskApi(transport, tracking),
    removed,
    synced,
  };
};

test.describe('tracked background task client', () => {
  test('projects create, status, workflow and cancel responses through tracking', async () => {
    const created = buildStatus('created');
    const polled = buildStatus('polled', { progress: 50 });
    const workflow = buildStatus('workflow', { progress: 75 });
    const cancelled = buildStatus('cancelled', { status: 'cancelled', progress: 100 });
    const harness = buildHarness({
      createTask: async () => created,
      getTaskStatus: async () => polled,
      updateWorkflowState: async () => workflow,
      cancelTask: async () => cancelled,
    });

    await harness.api.createTask({ task_type: 'character_generate' });
    await harness.api.getTaskStatus('polled');
    await harness.api.updateWorkflowState('workflow', { progress: 75 });
    await harness.api.cancelTask('cancelled');

    expect(harness.synced).toEqual(['created', 'polled', 'workflow', 'cancelled']);
    expect(harness.removed).toEqual([]);
  });

  test('projects task lists once through the list tracking boundary', async () => {
    const response: BackgroundTaskListResponse = {
      total: 2,
      items: [buildStatus('one'), buildStatus('two')],
    };
    const harness = buildHarness({ listTasks: async () => response });

    const result = await harness.api.listTasks({ active_only: true });

    expect(result).toBe(response);
    expect(harness.synced).toEqual(['one', 'two']);
  });

  test('removes missing status and cancel results instead of syncing unknown tasks', async () => {
    const missing = buildStatus('missing', {
      task_type: 'unknown',
      project_id: '',
      status: 'cancelled',
      progress: 100,
      error: 'task_missing',
    });
    const harness = buildHarness({
      getTaskStatus: async () => missing,
      cancelTask: async () => missing,
    });

    await harness.api.getTaskStatus('missing');
    await harness.api.cancelTask('missing');

    expect(harness.synced).toEqual([]);
    expect(harness.removed).toEqual(['missing', 'missing']);
  });

  test('returns a stale missing status without projecting or removing it', async () => {
    const polled = buildStatus('stale', {
      task_type: 'unknown',
      project_id: '',
      status: 'cancelled',
      progress: 100,
      error: 'task_missing',
    });
    let releaseStatus: (() => void) | undefined;
    const harness = buildHarness({
      getTaskStatus: async () => {
        await new Promise<void>((resolve) => {
          releaseStatus = resolve;
        });
        return polled;
      },
    });
    let ownerActive = true;

    const request = harness.api.getTaskStatus('stale', () => ownerActive);
    ownerActive = false;
    releaseStatus?.();
    const result = await request;

    expect(result).toBe(polled);
    expect(harness.synced).toEqual([]);
    expect(harness.removed).toEqual([]);
  });
});
