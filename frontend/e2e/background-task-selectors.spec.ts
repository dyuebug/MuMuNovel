import { expect, test } from '@playwright/test';

import * as featureSelectors from '../src/features/background-tasks/model/selectors';
import { getTrackedChapterCancellationMessage } from '../src/features/background-tasks/model/cancellation';
import {
  syncChapterActiveTaskListToStore,
  syncChapterTaskToStore,
  type BackgroundTaskStoreSyncPort,
} from '../src/features/background-tasks/storeSync';
import type { BackgroundTaskUpdate } from '../src/services/modules/backgroundTaskTypes';
import {
  mergeTrackedBackgroundTask,
  type TrackedBackgroundTask,
} from '../src/store/backgroundTaskModel';
import * as storeSelectors from '../src/store/backgroundTaskSelectors';

const buildTask = (
  taskId: string,
  overrides: Partial<TrackedBackgroundTask> = {},
): TrackedBackgroundTask => ({
  taskId,
  taskType: 'generate',
  projectId: 'project-1',
  status: 'running',
  progress: 0,
  message: '',
  createdAt: 1,
  updatedAt: 1,
  ...overrides,
});

test.describe('background task selectors', () => {
  test('selects the latest matching active task for the requested project', () => {
    const tasks = {
      old: buildTask('old', { updatedAt: 10 }),
      latest: buildTask('latest', { updatedAt: 30 }),
      completed: buildTask('completed', { status: 'completed', updatedAt: 50 }),
      otherType: buildTask('other-type', { taskType: 'analyze', updatedAt: 60 }),
      otherProject: buildTask('other-project', { projectId: 'project-2', updatedAt: 70 }),
    };

    expect(storeSelectors.selectLatestActiveBackgroundTask(
      tasks,
      'project-1',
      (task) => task.taskType === 'generate',
    )?.taskId).toBe('latest');
    expect(storeSelectors.selectLatestActiveBackgroundTask(tasks, null, () => true)).toBeNull();
  });

  test('feature model re-exports shared selectors from the store source of truth', () => {
    const selectorPairs = [
      [featureSelectors.selectBackgroundTaskList, storeSelectors.selectBackgroundTaskList],
      [featureSelectors.selectActiveBackgroundTasks, storeSelectors.selectActiveBackgroundTasks],
      [featureSelectors.selectVisibleBackgroundTasks, storeSelectors.selectVisibleBackgroundTasks],
      [featureSelectors.selectCurrentProjectActiveTaskCount, storeSelectors.selectCurrentProjectActiveTaskCount],
      [featureSelectors.selectTerminalBackgroundTaskCount, storeSelectors.selectTerminalBackgroundTaskCount],
      [featureSelectors.selectFailedBackgroundTaskCount, storeSelectors.selectFailedBackgroundTaskCount],
      [featureSelectors.selectRecoverableBackgroundTaskCount, storeSelectors.selectRecoverableBackgroundTaskCount],
      [featureSelectors.groupBackgroundTasksByCategory, storeSelectors.groupBackgroundTasksByCategory],
      [featureSelectors.selectBackgroundTaskSections, storeSelectors.selectBackgroundTaskSections],
    ];

    selectorPairs.forEach(([featureSelector, storeSelector]) => {
      expect(featureSelector).toBe(storeSelector);
    });
  });

  test('resolves only cancelled single-chapter task messages with error precedence', () => {
    expect(getTrackedChapterCancellationMessage(buildTask('cancelled', {
      taskType: 'chapter_single_generate',
      status: 'cancelled',
      message: '任务已取消',
      error: '用户取消了生成',
    }))).toBe('用户取消了生成');
    expect(getTrackedChapterCancellationMessage(buildTask('message-only', {
      taskType: 'chapter_single_generate',
      status: 'cancelled',
      message: '任务已取消',
    }))).toBe('任务已取消');
    expect(getTrackedChapterCancellationMessage(buildTask('running', {
      taskType: 'chapter_single_generate',
      status: 'running',
      message: '正在生成',
    }))).toBeNull();
    expect(getTrackedChapterCancellationMessage(buildTask('batch-cancelled', {
      taskType: 'chapters_batch_generate',
      status: 'cancelled',
      message: '批量任务已取消',
    }))).toBeNull();
  });
});

test.describe('background task model', () => {
  test('normalizes nullable failed chapter payloads at the store boundary', () => {
    const task = mergeTrackedBackgroundTask({
      task_id: 'batch-1',
      task_type: 'chapters_batch_generate',
      status: 'failed',
      failed_chapters: null,
    });

    expect(task.failedChapters).toEqual([]);
  });
});

test.describe('background task store sync boundary', () => {
  const buildPort = (knownProjectIds: string[] = []) => {
    const tasks = new Map<string, BackgroundTaskUpdate>();
    const port: BackgroundTaskStoreSyncPort = {
      getKnownProjectIds: () => new Set(knownProjectIds),
      upsertTask: (task) => tasks.set(task.task_id, task),
      removeTask: (taskId) => tasks.delete(taskId),
      pruneTasksByProjectIds: (projectIds) => {
        const allowed = new Set(projectIds);
        tasks.forEach((task, taskId) => {
          if (task.project_id && !allowed.has(task.project_id)) {
            tasks.delete(taskId);
          }
        });
      },
    };
    return { port, tasks };
  };

  test('writes a projected chapter task through the shared adapter', () => {
    const { port, tasks } = buildPort();
    syncChapterTaskToStore({
      taskType: 'chapter_single_generate',
      taskId: 'single-1',
      status: 'running',
      total: 1,
      completed: 0,
      projectId: 'project-1',
      currentChapterNumber: 2,
      checkpoint: { progress: 25, chapter_id: 'chapter-2' },
    }, port);

    expect(tasks.get('single-1')).toMatchObject({
        task_id: 'single-1',
        task_type: 'chapter_single_generate',
        project_id: 'project-1',
        status: 'running',
        progress: 25,
        message: '单章生成中：第 2 章 (0/1)',
        checkpoint: { progress: 25, chapter_id: 'chapter-2' },
    });
  });

  test('filters active chapter tasks to known projects and prunes stale project tasks', () => {
    const { port, tasks } = buildPort(['project-1']);
    tasks.set('stale', {
      task_id: 'stale',
      project_id: 'project-2',
      status: 'running',
    });

    const result = syncChapterActiveTaskListToStore({
        total: 2,
        items: [
          {
            task_type: 'chapters_batch_generate',
            project_id: 'project-1',
            batch_id: 'batch-known',
            status: 'running',
            total: 3,
            completed: 1,
          },
          {
            task_type: 'chapters_batch_generate',
            project_id: 'project-2',
            batch_id: 'batch-unknown',
            status: 'running',
            total: 3,
            completed: 1,
          },
        ],
    }, port);

    expect(result.items.map((item) => item.batch_id)).toEqual(['batch-known']);
    expect([...tasks.keys()]).toEqual(['batch-known']);
  });
});
