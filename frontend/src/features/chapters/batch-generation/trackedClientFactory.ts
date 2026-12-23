import { createTrackedChapterTask, toChapterTaskStoreInput, type ChapterTaskTrackingOperations } from '../trackedChapterTask';
import type { chapterBatchTaskApi } from '../../../services/modules/chapterBatchTasks';
import type { ChapterActiveTasksResponse } from '../../../services/modules/chapterTaskTypes';
import { shouldTrackResponse, type TrackedResponseGuard } from '../../background-tasks/trackedResponseGuard';

export type ChapterBatchTaskTransport = typeof chapterBatchTaskApi;

export interface ChapterBatchTaskTrackingOperations extends ChapterTaskTrackingOperations {
  syncActiveList: (response: ChapterActiveTasksResponse) => ChapterActiveTasksResponse;
}

export const createTrackedChapterBatchTaskApi = (
  transport: ChapterBatchTaskTransport,
  tracking: ChapterBatchTaskTrackingOperations,
) => {
  const task = createTrackedChapterTask('chapters_batch_generate', {
    read: (id) => transport.getBatchGenerateStatus(id),
    cancel: (id) => transport.cancelBatchGenerateTask(id),
    resume: (id) => transport.resumeBatchGenerateTask(id),
  }, tracking);

  return {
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
        tracking.syncChapterTask(toChapterTaskStoreInput('chapters_batch_generate', active.task, projectId));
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

    getBatchGenerateStatus: task.read,
    cancelBatchGenerateTask: task.cancel,
    resumeBatchGenerateTask: task.resume,
  };
};
