import type { chapterBatchTaskApi } from '../../../services/modules/chapterBatchTasks';
import type { BackgroundTaskUpdate } from '../../../services/modules/backgroundTaskTypes';
import type { ChapterActiveTasksResponse } from '../../../services/modules/chapterTaskTypes';
import type { ChapterTaskStoreUpdateInput } from '../../background-tasks/model/chapterTaskProjection';
import { shouldTrackResponse, StaleChapterTaskReadError, type TrackedResponseGuard } from '../../background-tasks/trackedResponseGuard';

export type ChapterBatchTaskTransport = typeof chapterBatchTaskApi;

export interface ChapterBatchTaskTrackingOperations {
  captureReadGuard?: () => (taskId: string) => boolean;
  syncActiveList: (response: ChapterActiveTasksResponse) => ChapterActiveTasksResponse;
  syncChapterTask: (input: ChapterTaskStoreUpdateInput) => BackgroundTaskUpdate;
  syncTaskUpdate: (input: BackgroundTaskUpdate) => BackgroundTaskUpdate;
}

export const createTrackedChapterBatchTaskApi = (
  transport: ChapterBatchTaskTransport,
  tracking: ChapterBatchTaskTrackingOperations,
) => ({
  createBatchGenerateTask: async (
    ...args: Parameters<ChapterBatchTaskTransport['createBatchGenerateTask']>
  ) => {
    const [projectId] = args;
    const created = await transport.createBatchGenerateTask(...args);
    tracking.syncTaskUpdate({
      task_id: created.batch_id,
      task_type: 'chapters_batch_generate',
      project_id: projectId,
      status: 'pending',
      progress: 0,
      stage_code: '6.writing',
      execution_mode: 'interactive',
      message: created.message || '批量生成任务已创建',
    });
    return created;
  },

  getBatchGenerateStatus: async (
    batchId: string,
    projectId?: string,
    guard?: TrackedResponseGuard,
  ) => {
    const accept = tracking.captureReadGuard?.();
    const status = await transport.getBatchGenerateStatus(batchId);
    if (accept?.(batchId) === false) throw new StaleChapterTaskReadError();
    if (status.batch_id !== batchId || !shouldTrackResponse(guard)) {
      return status;
    }
    tracking.syncChapterTask({
      taskType: 'chapters_batch_generate',
      taskId: status.batch_id,
      status: status.status,
      total: status.total,
      completed: status.completed,
      projectId,
      currentChapterNumber: status.current_chapter_number,
      errorMessage: status.error_message,
      stageCode: status.stage_code ?? '6.writing',
      executionMode: status.execution_mode ?? 'interactive',
      checkpoint: status.checkpoint ?? undefined,
      failedChapters: status.failed_chapters ?? undefined,
      activeStoryRepairPayload: status.active_story_repair_payload ?? undefined,
      terminalReason: status.terminal_reason,
      terminalLabel: status.terminal_label,
      reviewRequired: status.review_required,
      canResume: status.can_resume,
      createdAt: status.created_at,
      completedAt: status.completed_at,
    });
    return status;
  },

  getActiveBatchGenerateTask: async (
    projectId: string,
    guard?: TrackedResponseGuard,
  ) => {
    const accept = tracking.captureReadGuard?.();
    const active = await transport.getActiveBatchGenerateTask(projectId);
    if (active.task && accept?.(active.task.batch_id) === false) {
      return { has_active_task: false, task: null };
    }
    if (active.has_active_task && active.task && shouldTrackResponse(guard)) {
      tracking.syncChapterTask({
        taskType: 'chapters_batch_generate',
        taskId: active.task.batch_id,
        status: active.task.status,
        total: active.task.total,
        completed: active.task.completed,
        projectId,
        currentChapterNumber: active.task.current_chapter_number,
        stageCode: active.task.stage_code ?? '6.writing',
        executionMode: active.task.execution_mode ?? 'interactive',
        checkpoint: active.task.checkpoint ?? undefined,
        activeStoryRepairPayload: active.task.active_story_repair_payload ?? undefined,
        createdAt: active.task.created_at,
      });
    }
    return active;
  },

  listActiveTasks: async (
    ...args: Parameters<ChapterBatchTaskTransport['listActiveTasks']>
  ): Promise<ChapterActiveTasksResponse & { stale?: boolean }> => {
    const accept = tracking.captureReadGuard?.();
    const data = await transport.listActiveTasks(...args);
    if (!accept) return tracking.syncActiveList(data);
    const items = data.items.filter((item) => accept(item.batch_id));
    const synced = tracking.syncActiveList({ ...data, items });
    // 旧列表被过滤后不再能证明哪些任务已不存在，避免清理刚恢复的任务。
    return items.length === data.items.length ? synced : { ...synced, stale: true };
  },

  cancelBatchGenerateTask: async (batchId: string, projectId?: string) => {
    const cancelled = await transport.cancelBatchGenerateTask(batchId);
    tracking.syncTaskUpdate({
      task_id: cancelled.batch_id,
      task_type: 'chapters_batch_generate',
      project_id: projectId,
      status: 'cancelled',
      progress: 100,
      message: cancelled.message || '批量生成任务已取消',
    });
    return cancelled;
  },

  resumeBatchGenerateTask: async (batchId: string, projectId?: string) => {
    const resumed = await transport.resumeBatchGenerateTask(batchId);
    tracking.syncChapterTask({
      taskType: resumed.task_type ?? 'chapters_batch_generate',
      taskId: resumed.batch_id,
      status: resumed.status,
      total: resumed.total_chapters,
      completed: resumed.completed_chapters,
      projectId: resumed.project_id ?? projectId,
      stageCode: resumed.stage_code ?? '6.writing.loading',
      executionMode: resumed.execution_mode ?? 'interactive',
      checkpoint: resumed.checkpoint ?? undefined,
      createdAt: resumed.created_at,
    });
    return resumed;
  },
});
