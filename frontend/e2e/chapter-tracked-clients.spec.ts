import { expect, test } from '@playwright/test';

import { captureTaskReadGuard, StaleChapterTaskReadError } from '../src/features/background-tasks/trackedResponseGuard';
import { mergeTrackedBackgroundTask, type TrackedBackgroundTask } from '../src/store/backgroundTaskModel';

import {
  createTrackedChapterBatchTaskApi,
  type ChapterBatchTaskTrackingOperations,
  type ChapterBatchTaskTransport,
} from '../src/features/chapters/batch-generation/trackedClientFactory';
import {
  createTrackedChapterSingleTaskApi,
  type ChapterSingleTaskTrackingOperations,
  type ChapterSingleTaskTransport,
} from '../src/features/chapters/workflows/trackedSingleTaskClientFactory';
import {
  createTrackedChapterApi,
  type ChapterAnalysisTransport,
  type ChapterTaskTrackingOperations,
} from '../src/features/chapters/trackedClientFactory';
import { createPendingChapterAnalysisTaskTracker } from '../src/features/chapters/analysisTaskTrackingFactory';
import { buildChapterAnalysisTaskStoreUpdate } from '../src/features/background-tasks/model/chapterTaskProjection';
import type { BackgroundTaskUpdate } from '../src/services/modules/backgroundTaskTypes';
import type {
  ChapterActiveTasksResponse,
  ChapterBatchGenerateStatusResponse,
} from '../src/services/modules/chapterTaskTypes';
import type { AnalysisTask } from '../src/types';

const unexpected = async (): Promise<never> => {
  throw new Error('unexpected transport call');
};

const passthroughUpdate = (input: BackgroundTaskUpdate) => input;

const buildBatchStatus = (
  overrides: Partial<ChapterBatchGenerateStatusResponse> = {},
): ChapterBatchGenerateStatusResponse => ({
  batch_id: 'batch-1',
  status: 'running',
  total: 8,
  completed: 3,
  current_chapter_id: 'chapter-4',
  current_chapter_number: 4,
  checkpoint: { progress: 45 },
  ...overrides,
});

test.describe('tracked chapter batch task client', () => {
  test('projects create, poll, active list, cancel and resume through injected ports', async () => {
    const taskUpdates: BackgroundTaskUpdate[] = [];
    const chapterUpdates: Parameters<ChapterBatchTaskTrackingOperations['syncChapterTask']>[0][] = [];
    const activeLists: ChapterActiveTasksResponse[] = [];
    const transport: ChapterBatchTaskTransport = {
      createBatchGenerateTask: async () => ({
        batch_id: 'batch-created',
        message: 'created',
        chapters_to_generate: [],
        estimated_time_minutes: 1,
      }),
      getBatchGenerateStatus: async () => buildBatchStatus(),
      getActiveBatchGenerateTask: async () => ({
        has_active_task: true,
        task: {
          batch_id: 'batch-active',
          status: 'running',
          total: 10,
          completed: 2,
          current_chapter_number: 3,
        },
      }),
      listActiveTasks: async () => ({
        total: 1,
        items: [{
          task_type: 'chapters_batch_generate',
          project_id: 'project-1',
          batch_id: 'batch-listed',
          status: 'running',
          total: 5,
          completed: 1,
        }],
      }),
      cancelBatchGenerateTask: async () => ({
        message: 'cancelled',
        batch_id: 'batch-cancelled',
        completed_chapters: 2,
        total_chapters: 8,
      }),
      resumeBatchGenerateTask: async () => ({
        message: 'resumed',
        batch_id: 'batch-resumed',
        project_id: 'project-remote',
        status: 'running',
        total_chapters: 8,
        completed_chapters: 3,
        current_chapter_id: 'chapter-4',
        checkpoint: { retry: 1 },
      }),
    };
    const tracking: ChapterBatchTaskTrackingOperations = {
      syncActiveList: (response) => {
        activeLists.push(response);
        return response;
      },
      syncChapterTask: (input) => {
        chapterUpdates.push(input);
        return passthroughUpdate({
          task_id: input.taskId,
          task_type: input.taskType,
          status: 'running',
          progress: 0,
          message: '',
        });
      },
      syncTaskUpdate: (input) => {
        taskUpdates.push(input);
        return input;
      },
    };
    const api = createTrackedChapterBatchTaskApi(transport, tracking);

    await api.createBatchGenerateTask('project-1', {
      start_chapter_number: 1,
      count: 2,
      enable_analysis: true,
      style_id: 1,
      target_word_count: 2000,
    });
    await api.getBatchGenerateStatus('batch-1', 'project-1');
    await api.getActiveBatchGenerateTask('project-1');
    await api.listActiveTasks(10);
    await api.cancelBatchGenerateTask('batch-cancelled', 'project-1');
    await api.resumeBatchGenerateTask('batch-resumed', 'project-fallback');

    expect(taskUpdates).toMatchObject([
      {
        task_id: 'batch-created',
        task_type: 'chapters_batch_generate',
        project_id: 'project-1',
        status: 'pending',
      },
      {
        task_id: 'batch-cancelled',
        project_id: 'project-1',
        status: 'cancelled',
      },
    ]);
    expect(chapterUpdates).toMatchObject([
      {
        taskId: 'batch-1',
        projectId: 'project-1',
        currentChapterNumber: 4,
        checkpoint: { progress: 45 },
      },
      {
        taskId: 'batch-active',
        projectId: 'project-1',
        currentChapterNumber: 3,
      },
      {
        taskId: 'batch-resumed',
        projectId: 'project-remote',
        checkpoint: { retry: 1 },
      },
    ]);
    expect(activeLists).toHaveLength(1);
    expect(activeLists[0].items[0].batch_id).toBe('batch-listed');
  });

  test('ignores stale restore and list responses when cancellation wins', async () => {
    const written: string[] = [];
    let cancelled = false;
    const task = { ...buildBatchStatus(), project_id: 'project-1', task_type: 'chapters_batch_generate' as const };
    const client = createTrackedChapterBatchTaskApi({
      createBatchGenerateTask: unexpected,
      getBatchGenerateStatus: unexpected,
      getActiveBatchGenerateTask: async () => ({ has_active_task: true, task }),
      listActiveTasks: async () => ({ items: [task], total: 1 }),
      cancelBatchGenerateTask: unexpected,
      resumeBatchGenerateTask: unexpected,
    }, {
      captureReadGuard: () => () => !cancelled,
      syncActiveList: (list) => { written.push(...list.items.map((item) => item.batch_id)); return list; },
      syncChapterTask: (input) => { written.push(input.taskId); return { task_id: input.taskId }; },
      syncTaskUpdate: passthroughUpdate,
    });
    const restore = client.getActiveBatchGenerateTask('project-1');
    const list = client.listActiveTasks();
    cancelled = true;
    expect((await restore).has_active_task).toBe(false);
    expect(await list).toMatchObject({ items: [], stale: true });
    expect(written).toEqual([]);
  });

  test('keeps live progress updates but rejects a prior run even with the same id and timestamp', async () => {
    let tasks: Record<string, TrackedBackgroundTask> = {};
    const put = (status: TrackedBackgroundTask['status'], progress = 0) => {
      const next = mergeTrackedBackgroundTask({
        task_id: 'batch-1', task_type: 'chapters_batch_generate', status, progress, message: '',
      }, tasks['batch-1'], 123);
      tasks = { 'batch-1': next };
    };
    const capture = () => captureTaskReadGuard(() => tasks);
    const writes: string[] = [];
    const client = createTrackedChapterBatchTaskApi({
      createBatchGenerateTask: unexpected,
      getBatchGenerateStatus: async () => buildBatchStatus({ status: 'completed' }),
      getActiveBatchGenerateTask: unexpected,
      listActiveTasks: unexpected,
      cancelBatchGenerateTask: unexpected,
      resumeBatchGenerateTask: unexpected,
    }, {
      captureReadGuard: capture,
      syncActiveList: (list) => list,
      syncChapterTask: (input) => {
        writes.push(input.status);
        return { task_id: input.taskId, task_type: input.taskType, status: 'completed', progress: 100, message: '' };
      },
      syncTaskUpdate: passthroughUpdate,
    });
    put('running', 20);
    const old = client.getBatchGenerateStatus('batch-1');
    put('cancelled', 100);
    put('pending');
    await expect(old).rejects.toBeInstanceOf(StaleChapterTaskReadError);
    expect(writes).toEqual([]);

    const latest = client.getBatchGenerateStatus('batch-1');
    put('running', 25);
    put('running', 70);
    await expect(latest).resolves.toMatchObject({ status: 'completed' });
    expect(writes).toEqual(['completed']);
  });

  test('a removed task cannot be recreated by a delayed list, restore or status request', async () => {
    const task = { ...buildBatchStatus(), project_id: 'project-1', task_type: 'chapters_batch_generate' as const };
    const running = () => mergeTrackedBackgroundTask({
      task_id: task.batch_id, task_type: task.task_type, status: 'running', progress: 20, message: '',
    }, undefined, 123);
    let tasks: Record<string, TrackedBackgroundTask> = { [task.batch_id]: running() };
    const client = createTrackedChapterBatchTaskApi({
      createBatchGenerateTask: unexpected,
      getBatchGenerateStatus: async () => task,
      getActiveBatchGenerateTask: async () => ({ has_active_task: true, task }),
      listActiveTasks: async () => ({ items: [task], total: 1 }),
      cancelBatchGenerateTask: unexpected,
      resumeBatchGenerateTask: unexpected,
    }, {
      captureReadGuard: () => captureTaskReadGuard(() => tasks),
      syncActiveList: (list) => list,
      syncChapterTask: () => { throw new Error('stale write'); },
      syncTaskUpdate: passthroughUpdate,
    });
    const restore = client.getActiveBatchGenerateTask('project-1');
    const list = client.listActiveTasks();
    const status = client.getBatchGenerateStatus(task.batch_id);
    tasks = {};
    expect(await restore).toEqual({ has_active_task: false, task: null });
    expect(await list).toMatchObject({ items: [], stale: true });
    await expect(status).rejects.toBeInstanceOf(StaleChapterTaskReadError);
    expect(captureTaskReadGuard(() => tasks)('new-task')).toBe(true);

    tasks = { [task.batch_id]: running() };
    const old = client.getBatchGenerateStatus(task.batch_id);
    tasks = { [task.batch_id]: running() };
    await expect(old).rejects.toBeInstanceOf(StaleChapterTaskReadError);
  });

  test('does not project an absent active batch task', async () => {
    let projections = 0;
    const api = createTrackedChapterBatchTaskApi({
      createBatchGenerateTask: unexpected,
      getBatchGenerateStatus: unexpected,
      getActiveBatchGenerateTask: async () => ({ has_active_task: false, task: null }),
      listActiveTasks: unexpected,
      cancelBatchGenerateTask: unexpected,
      resumeBatchGenerateTask: unexpected,
    }, {
      syncActiveList: (response) => response,
      syncChapterTask: (input) => {
        projections += 1;
        return passthroughUpdate({
          task_id: input.taskId,
          task_type: input.taskType,
          status: 'pending',
          progress: 0,
          message: '',
        });
      },
      syncTaskUpdate: passthroughUpdate,
    });

    await api.getActiveBatchGenerateTask('project-1');

    expect(projections).toBe(0);
  });

  test('does not project a batch status after its owner becomes stale', async () => {
    let projections = 0;
    const status = buildBatchStatus();
    let releaseStatus: (() => void) | undefined;
    const api = createTrackedChapterBatchTaskApi({
      createBatchGenerateTask: unexpected,
      getBatchGenerateStatus: async () => {
        await new Promise<void>((resolve) => {
          releaseStatus = resolve;
        });
        return status;
      },
      getActiveBatchGenerateTask: unexpected,
      listActiveTasks: unexpected,
      cancelBatchGenerateTask: unexpected,
      resumeBatchGenerateTask: unexpected,
    }, {
      syncActiveList: (response) => response,
      syncChapterTask: (input) => {
        projections += 1;
        return passthroughUpdate({
          task_id: input.taskId,
          task_type: input.taskType,
          status: 'running',
          progress: 0,
          message: '',
        });
      },
      syncTaskUpdate: passthroughUpdate,
    });
    let ownerActive = true;

    const request = api.getBatchGenerateStatus('batch-1', 'project-1', () => ownerActive);
    ownerActive = false;
    releaseStatus?.();
    expect(await request).toBe(status);
    expect(projections).toBe(0);
  });
});

test.describe('tracked chapter single task client', () => {
  test('normalizes create and preserves chapter identity across poll and resume', async () => {
    const taskUpdates: BackgroundTaskUpdate[] = [];
    const chapterUpdates: Parameters<ChapterSingleTaskTrackingOperations['syncChapterTask']>[0][] = [];
    const transport: ChapterSingleTaskTransport = {
      createSingleGenerateTask: async () => ({
        task_id: 'single-created',
        chapter_id: '',
        status: 'queued',
        message: 'created',
      }),
      getSingleGenerateTaskStatus: async () => buildBatchStatus({
        batch_id: 'single-polled',
        current_chapter_id: 'chapter-polled',
        checkpoint: { attempt: 2 },
      }),
      cancelSingleGenerateTask: async () => ({
        message: 'cancelled',
        batch_id: 'single-cancelled',
        completed_chapters: 0,
        total_chapters: 1,
      }),
      resumeSingleGenerateTask: async () => ({
        message: 'resumed',
        batch_id: 'single-resumed',
        status: 'running',
        total_chapters: 1,
        completed_chapters: 0,
        checkpoint: { chapter_id: 'chapter-checkpoint' },
      }),
    };
    const api = createTrackedChapterSingleTaskApi(transport, {
      syncChapterTask: (input) => {
        chapterUpdates.push(input);
        return passthroughUpdate({
          task_id: input.taskId,
          task_type: input.taskType,
          status: 'running',
          progress: 0,
          message: '',
        });
      },
      syncTaskUpdate: (input) => {
        taskUpdates.push(input);
        return input;
      },
    });

    await api.createSingleGenerateTask('chapter-requested', {}, 'project-1');
    await api.getSingleGenerateTaskStatus('single-polled', 'project-1');
    await api.cancelSingleGenerateTask('single-cancelled', 'project-1');
    await api.resumeSingleGenerateTask('single-resumed', 'project-1');

    expect(taskUpdates).toMatchObject([
      {
        task_id: 'single-created',
        status: 'pending',
        progress: 0,
        checkpoint: { chapter_id: 'chapter-requested' },
      },
      {
        task_id: 'single-cancelled',
        status: 'cancelled',
      },
    ]);
    expect(chapterUpdates).toMatchObject([
      {
        taskId: 'single-polled',
        checkpoint: { attempt: 2, chapter_id: 'chapter-polled' },
      },
      {
        taskId: 'single-resumed',
        projectId: 'project-1',
        checkpoint: { chapter_id: 'chapter-checkpoint' },
      },
    ]);
  });

  test('does not project a single chapter status after its owner becomes stale', async () => {
    let projections = 0;
    const status = buildBatchStatus({ batch_id: 'single-stale' });
    let releaseStatus: (() => void) | undefined;
    const api = createTrackedChapterSingleTaskApi({
      createSingleGenerateTask: unexpected,
      getSingleGenerateTaskStatus: async () => {
        await new Promise<void>((resolve) => {
          releaseStatus = resolve;
        });
        return status;
      },
      cancelSingleGenerateTask: unexpected,
      resumeSingleGenerateTask: unexpected,
    }, {
      syncChapterTask: (input) => {
        projections += 1;
        return passthroughUpdate({
          task_id: input.taskId,
          task_type: input.taskType,
          status: 'running',
          progress: 0,
          message: '',
        });
      },
      syncTaskUpdate: passthroughUpdate,
    });
    let ownerActive = true;

    const request = api.getSingleGenerateTaskStatus(
      'single-stale',
      'project-1',
      () => ownerActive,
    );
    ownerActive = false;
    releaseStatus?.();
    expect(await request).toBe(status);
    expect(projections).toBe(0);
  });
});

test.describe('tracked chapter analysis client', () => {
  test('projects single, batch and trigger results while preserving transport methods', async () => {
    const analysisUpdates: Array<{ task: AnalysisTask; projectId?: string }> = [];
    const taskUpdates: BackgroundTaskUpdate[] = [];
    const running = (chapterId: string, taskId: string): AnalysisTask => ({
      has_task: true,
      task_id: taskId,
      chapter_id: chapterId,
      status: 'running',
      progress: 35,
    });
    const transport: ChapterAnalysisTransport & { marker: () => string } = {
      marker: () => 'preserved',
      getChapterAnalysisStatus: async (chapterId) => running(chapterId, 'analysis-one'),
      getBatchChapterAnalysisStatus: async () => ({
        project_id: 'project-1',
        total: 2,
        items: {
          'chapter-1': running('chapter-1', 'analysis-one'),
          'chapter-2': running('chapter-2', 'analysis-two'),
        },
      }),
      triggerChapterAnalysis: async (chapterId) => ({
        task_id: 'analysis-created',
        chapter_id: chapterId,
        status: 'pending',
        message: 'created',
      }),
    };
    const tracking: ChapterTaskTrackingOperations = {
      syncAnalysisTask: (task, projectId) => {
        analysisUpdates.push({ task, projectId });
        return null;
      },
      syncTaskUpdate: (input) => {
        taskUpdates.push(input);
        return input;
      },
    };
    const api = createTrackedChapterApi(transport, tracking);

    await api.getChapterAnalysisStatus('chapter-1', 'project-1');
    await api.getBatchChapterAnalysisStatus(['chapter-1', 'chapter-2'], 'project-1');
    await api.triggerChapterAnalysis('chapter-3', 'project-1');

    expect(api.marker()).toBe('preserved');
    expect(analysisUpdates.map(({ task }) => task.task_id)).toEqual([
      'analysis-one',
      'analysis-one',
      'analysis-two',
    ]);
    expect(analysisUpdates.every(({ projectId }) => projectId === 'project-1')).toBe(true);
    expect(taskUpdates).toHaveLength(1);
    expect(taskUpdates[0]).toMatchObject({
      task_id: 'analysis-created',
      task_type: 'chapter_analysis',
      project_id: 'project-1',
      checkpoint: { chapter_id: 'chapter-3' },
    });
    expect('upsertChapterAnalysisTaskToStore' in api).toBe(false);
  });

  test('tracks a locally discovered pending analysis task through an explicit feature command', () => {
    const updates: BackgroundTaskUpdate[] = [];
    const trackPendingTask = createPendingChapterAnalysisTaskTracker((task, projectId) => {
      const update = buildChapterAnalysisTaskStoreUpdate(
        task,
        projectId,
        undefined,
        '2026-08-13T12:00:00.000Z',
      );
      if (update) updates.push(update);
      return update;
    });

    const task = trackPendingTask({
      taskId: 'analysis-discovered',
      chapterId: 'chapter-4',
      projectId: 'project-1',
    });

    expect(task).toEqual({
      has_task: true,
      task_id: 'analysis-discovered',
      chapter_id: 'chapter-4',
      status: 'pending',
      progress: 0,
    });
    expect(updates).toHaveLength(1);
    expect(updates[0]).toMatchObject({
      task_id: 'analysis-discovered',
      project_id: 'project-1',
      status: 'pending',
      progress: 0,
      message: '章节分析进行中 (0%)',
      checkpoint: { chapter_id: 'chapter-4' },
    });
  });

  test('does not project an analysis status after its owner becomes stale', async () => {
    const status: AnalysisTask = {
      has_task: true,
      task_id: 'analysis-stale',
      chapter_id: 'chapter-1',
      status: 'running',
      progress: 20,
    };
    let projections = 0;
    let releaseStatus: (() => void) | undefined;
    const api = createTrackedChapterApi({
      getChapterAnalysisStatus: async () => {
        await new Promise<void>((resolve) => {
          releaseStatus = resolve;
        });
        return status;
      },
      getBatchChapterAnalysisStatus: unexpected,
      triggerChapterAnalysis: unexpected,
    }, {
      syncAnalysisTask: () => {
        projections += 1;
        return null;
      },
      syncTaskUpdate: passthroughUpdate,
    });
    let ownerActive = true;

    const request = api.getChapterAnalysisStatus(
      'chapter-1',
      'project-1',
      undefined,
      () => ownerActive,
    );
    ownerActive = false;
    releaseStatus?.();
    expect(await request).toBe(status);
    expect(projections).toBe(0);
  });
});

test('chapter reads preserve the wire response, enforce task identity and project mode-specific checkpoints', async () => {
  const updates: Parameters<ChapterSingleTaskTrackingOperations['syncChapterTask']>[0][] = [];
  const status = buildBatchStatus({
    batch_id: 'task', current_chapter_id: 'latest',
    checkpoint: Object.freeze({ chapter_id: 'previous', attempt: 2 }),
    terminal_reason: 'manual_review', review_required: true, can_resume: false,
  });
  const tracking: ChapterSingleTaskTrackingOperations = {
    syncChapterTask(input) {
      updates.push(input);
      return { task_id: input.taskId, task_type: input.taskType, status: 'running', progress: 0, message: '' };
    },
    syncTaskUpdate: unexpected,
  };
  const single = createTrackedChapterSingleTaskApi({
    createSingleGenerateTask: unexpected, getSingleGenerateTaskStatus: async () => status,
    cancelSingleGenerateTask: unexpected, resumeSingleGenerateTask: unexpected,
  }, tracking);
  const batch = createTrackedChapterBatchTaskApi({
    createBatchGenerateTask: unexpected, getBatchGenerateStatus: async () => status,
    getActiveBatchGenerateTask: unexpected, listActiveTasks: unexpected,
    cancelBatchGenerateTask: unexpected, resumeBatchGenerateTask: unexpected,
  }, { ...tracking, syncActiveList: unexpected });

  for (const read of [single.getSingleGenerateTaskStatus, batch.getBatchGenerateStatus]) {
    expect(await read('different')).toBe(status);
    expect(await read('task')).toBe(status);
  }
  expect(updates).toMatchObject([
    { taskType: 'chapter_single_generate', checkpoint: { chapter_id: 'latest', attempt: 2 } },
    { taskType: 'chapters_batch_generate', checkpoint: { chapter_id: 'previous', attempt: 2 } },
  ]);
  for (const update of updates) {
    expect(update).toMatchObject({ terminalReason: 'manual_review', reviewRequired: true, canResume: false });
  }
});

test('late or unrelated chapter commands cannot overwrite another run', async () => {
  const projected: string[] = [];
  const cancelled = { batch_id: 'task', message: '', completed_chapters: 0, total_chapters: 1 };
  const resumed = { ...cancelled, status: 'pending', resumed_from_batch_id: 'task' };
  let revision = 0;
  const api = createTrackedChapterSingleTaskApi({
    createSingleGenerateTask: unexpected, getSingleGenerateTaskStatus: unexpected,
    cancelSingleGenerateTask: async () => cancelled,
    resumeSingleGenerateTask: async () => resumed,
  }, {
    captureReadGuard: () => {
      const before = revision;
      return () => revision === before;
    },
    syncTaskUpdate(input) {
      projected.push(input.task_id);
      return input;
    },
    syncChapterTask(input) {
      projected.push(input.taskId);
      return { task_id: input.taskId, task_type: input.taskType, status: 'pending', progress: 0, message: '' };
    },
  });
  const cancel = api.cancelSingleGenerateTask('task');
  const resume = api.resumeSingleGenerateTask('task');
  revision += 1;
  expect(await cancel).toBe(cancelled);
  expect(await resume).toBe(resumed);
  await api.cancelSingleGenerateTask('other');
  await api.resumeSingleGenerateTask('other');
  expect(projected).toEqual([]);
  resumed.batch_id = 'replacement';
  await api.resumeSingleGenerateTask('task');
  expect(projected).toEqual(['replacement']);
});
