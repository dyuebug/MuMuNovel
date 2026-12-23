import type { BackgroundTaskUpdate } from '../../services/modules/backgroundTaskTypes';
import type {
  ChapterBatchCancelResponse,
  ChapterBatchGenerateStatusResponse,
  ChapterBatchResumeResponse,
  ChapterGenerationTaskType,
} from '../../services/modules/chapterTaskTypes';
import type { ChapterTaskStoreUpdateInput } from '../background-tasks/model/chapterTaskProjection';
import {
  shouldTrackResponse,
  StaleChapterTaskReadError,
  type TrackedResponseGuard,
} from '../background-tasks/trackedResponseGuard';

export interface ChapterTaskTrackingOperations {
  captureReadGuard?: () => (taskId: string) => boolean;
  syncChapterTask: (input: ChapterTaskStoreUpdateInput) => BackgroundTaskUpdate;
  syncTaskUpdate: (input: BackgroundTaskUpdate) => BackgroundTaskUpdate;
}

interface TaskTransport {
  read: (id: string) => Promise<ChapterBatchGenerateStatusResponse>;
  cancel: (id: string) => Promise<ChapterBatchCancelResponse>;
  resume: (id: string) => Promise<ChapterBatchResumeResponse>;
}

const checkpointFor = (
  type: ChapterGenerationTaskType,
  { checkpoint, current_chapter_id }: ChapterBatchGenerateStatusResponse | ChapterBatchResumeResponse,
) => type === 'chapter_single_generate'
  ? { ...checkpoint, chapter_id: current_chapter_id ?? checkpoint?.chapter_id ?? null }
  : checkpoint ?? undefined;

export const toChapterTaskStoreInput = (
  taskType: ChapterGenerationTaskType,
  status: ChapterBatchGenerateStatusResponse,
  projectId?: string,
): ChapterTaskStoreUpdateInput => ({
  taskType,
  taskId: status.batch_id,
  status: status.status,
  total: status.total,
  completed: status.completed,
  projectId,
  currentChapterNumber: status.current_chapter_number,
  errorMessage: status.error_message,
  stageCode: status.stage_code ?? '6.writing',
  executionMode: status.execution_mode ?? 'interactive',
  checkpoint: checkpointFor(taskType, status),
  failedChapters: status.failed_chapters ?? undefined,
  activeStoryRepairPayload: status.active_story_repair_payload ?? undefined,
  terminalReason: status.terminal_reason,
  terminalLabel: status.terminal_label,
  reviewRequired: status.review_required,
  canResume: status.can_resume,
  createdAt: status.created_at,
  completedAt: status.completed_at,
});

export const createTrackedChapterTask = (
  taskType: ChapterGenerationTaskType,
  transport: TaskTransport,
  tracking: ChapterTaskTrackingOperations,
) => ({
  async read(id: string, projectId?: string, guard?: TrackedResponseGuard) {
    const accept = tracking.captureReadGuard?.();
    const status = await transport.read(id);
    if (accept?.(id) === false) throw new StaleChapterTaskReadError();
    if (status.batch_id === id && shouldTrackResponse(guard)) {
      tracking.syncChapterTask(toChapterTaskStoreInput(taskType, status, projectId));
    }
    return status;
  },

  async cancel(id: string, projectId?: string) {
    const accept = tracking.captureReadGuard?.();
    const cancelled = await transport.cancel(id);
    if (cancelled.batch_id !== id || accept?.(id) === false) return cancelled;
    tracking.syncTaskUpdate({
      task_id: cancelled.batch_id,
      task_type: taskType,
      project_id: projectId,
      status: 'cancelled',
      progress: 100,
      message: cancelled.message || (taskType === 'chapter_single_generate' ? '单章生成任务已取消' : '批量生成任务已取消'),
    });
    return cancelled;
  },

  async resume(id: string, projectId?: string) {
    const accept = tracking.captureReadGuard?.();
    const resumed = await transport.resume(id);
    const sourceId = resumed.resumed_from_batch_id ?? resumed.batch_id;
    if (sourceId !== id || accept?.(id) === false || accept?.(resumed.batch_id) === false) return resumed;
    tracking.syncChapterTask({
      taskType: taskType === 'chapter_single_generate' ? taskType : resumed.task_type ?? taskType,
      taskId: resumed.batch_id,
      status: resumed.status,
      total: resumed.total_chapters,
      completed: resumed.completed_chapters,
      projectId: resumed.project_id ?? projectId,
      stageCode: resumed.stage_code ?? '6.writing.loading',
      executionMode: resumed.execution_mode ?? 'interactive',
      checkpoint: checkpointFor(taskType, resumed),
      createdAt: resumed.created_at,
    });
    return resumed;
  },
});
