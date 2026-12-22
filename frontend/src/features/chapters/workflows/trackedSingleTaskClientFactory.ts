import type { chapterSingleTaskApi } from '../../../services/modules/chapterSingleTasks';
import type { BackgroundTaskUpdate } from '../../../services/modules/backgroundTaskTypes';
import type { ChapterTaskStoreUpdateInput } from '../../background-tasks/model/chapterTaskProjection';
import { normalizeChapterTaskStatus } from '../../background-tasks/model/chapterTaskProjection';
import { shouldTrackResponse, StaleChapterTaskReadError, type TrackedResponseGuard } from '../../background-tasks/trackedResponseGuard';

export type ChapterSingleTaskTransport = typeof chapterSingleTaskApi;

export interface ChapterSingleTaskTrackingOperations {
  captureReadGuard?: () => (taskId: string) => boolean;
  syncChapterTask: (input: ChapterTaskStoreUpdateInput) => BackgroundTaskUpdate;
  syncTaskUpdate: (input: BackgroundTaskUpdate) => BackgroundTaskUpdate;
}

export const createTrackedChapterSingleTaskApi = (
  transport: ChapterSingleTaskTransport,
  tracking: ChapterSingleTaskTrackingOperations,
) => ({
  createSingleGenerateTask: async (
    chapterId: string,
    payload: Parameters<ChapterSingleTaskTransport['createSingleGenerateTask']>[1],
    projectId?: string,
  ) => {
    const created = await transport.createSingleGenerateTask(chapterId, payload);
    const status = normalizeChapterTaskStatus(created.status);
    tracking.syncTaskUpdate({
      task_id: created.task_id,
      task_type: 'chapter_single_generate',
      project_id: projectId,
      status,
      progress: status === 'pending' ? 0 : 10,
      stage_code: '6.writing',
      execution_mode: 'interactive',
      message: created.message || '单章后台任务已创建',
      checkpoint: { chapter_id: created.chapter_id || chapterId },
      active_story_repair_payload: created.active_story_repair_payload ?? undefined,
    });
    return created;
  },

  getSingleGenerateTaskStatus: async (
    taskId: string,
    projectId?: string,
    guard?: TrackedResponseGuard,
  ) => {
    const accept = tracking.captureReadGuard?.();
    const status = await transport.getSingleGenerateTaskStatus(taskId);
    if (accept?.(taskId) === false) throw new StaleChapterTaskReadError();
    if (status.batch_id !== taskId || !shouldTrackResponse(guard)) {
      return status;
    }
    tracking.syncChapterTask({
      taskType: 'chapter_single_generate',
      taskId: status.batch_id,
      status: status.status,
      total: status.total,
      completed: status.completed,
      projectId,
      currentChapterNumber: status.current_chapter_number,
      errorMessage: status.error_message,
      stageCode: status.stage_code ?? '6.writing',
      executionMode: status.execution_mode ?? 'interactive',
      checkpoint: {
        ...(status.checkpoint ?? {}),
        chapter_id: status.current_chapter_id ?? status.checkpoint?.chapter_id ?? null,
      },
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

  cancelSingleGenerateTask: async (taskId: string, projectId?: string) => {
    const cancelled = await transport.cancelSingleGenerateTask(taskId);
    tracking.syncTaskUpdate({
      task_id: cancelled.batch_id,
      task_type: 'chapter_single_generate',
      project_id: projectId,
      status: 'cancelled',
      progress: 100,
      message: cancelled.message || '单章生成任务已取消',
    });
    return cancelled;
  },

  resumeSingleGenerateTask: async (taskId: string, projectId?: string) => {
    const resumed = await transport.resumeSingleGenerateTask(taskId);
    tracking.syncChapterTask({
      taskType: 'chapter_single_generate',
      taskId: resumed.batch_id,
      status: resumed.status,
      total: resumed.total_chapters,
      completed: resumed.completed_chapters,
      projectId: resumed.project_id ?? projectId,
      stageCode: resumed.stage_code ?? '6.writing.loading',
      executionMode: resumed.execution_mode ?? 'interactive',
      checkpoint: {
        ...(resumed.checkpoint ?? {}),
        chapter_id: resumed.current_chapter_id ?? resumed.checkpoint?.chapter_id ?? null,
      },
      createdAt: resumed.created_at,
    });
    return resumed;
  },
});
