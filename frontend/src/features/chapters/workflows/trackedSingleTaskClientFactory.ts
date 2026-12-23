import { createTrackedChapterTask, type ChapterTaskTrackingOperations } from '../trackedChapterTask';
import type { chapterSingleTaskApi } from '../../../services/modules/chapterSingleTasks';
import { normalizeChapterTaskStatus } from '../../background-tasks/model/chapterTaskProjection';

export type ChapterSingleTaskTransport = typeof chapterSingleTaskApi;

export type ChapterSingleTaskTrackingOperations = ChapterTaskTrackingOperations;

export const createTrackedChapterSingleTaskApi = (
  transport: ChapterSingleTaskTransport,
  tracking: ChapterSingleTaskTrackingOperations,
) => {
  const task = createTrackedChapterTask('chapter_single_generate', {
    read: (id) => transport.getSingleGenerateTaskStatus(id),
    cancel: (id) => transport.cancelSingleGenerateTask(id),
    resume: (id) => transport.resumeSingleGenerateTask(id),
  }, tracking);

  return {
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

    getSingleGenerateTaskStatus: task.read,
    cancelSingleGenerateTask: task.cancel,
    resumeSingleGenerateTask: task.resume,
  };
};
