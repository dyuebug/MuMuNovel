import type { chapterApi } from '../../services/modules/chapters';
import type { BackgroundTaskUpdate } from '../../services/modules/backgroundTaskTypes';
import type { AnalysisTask } from '../../types';
import { shouldTrackResponse, type TrackedResponseGuard } from '../background-tasks/trackedResponseGuard';

export type ChapterAnalysisTransport = Pick<
  typeof chapterApi,
  'getChapterAnalysisStatus' | 'getBatchChapterAnalysisStatus' | 'triggerChapterAnalysis'
>;

export interface ChapterTaskTrackingOperations {
  syncAnalysisTask: (
    task: AnalysisTask,
    projectId?: string,
    messageOverride?: string,
  ) => BackgroundTaskUpdate | null;
  syncTaskUpdate: (input: BackgroundTaskUpdate) => BackgroundTaskUpdate;
}

export const createTrackedChapterApi = <TTransport extends ChapterAnalysisTransport>(
  transport: TTransport,
  tracking: ChapterTaskTrackingOperations,
) => ({
  ...transport,

  getChapterAnalysisStatus: async (
    chapterId: string,
    projectId?: string,
    config?: Parameters<TTransport['getChapterAnalysisStatus']>[1],
    guard?: TrackedResponseGuard,
  ) => {
    const status = await transport.getChapterAnalysisStatus(chapterId, config);
    if (shouldTrackResponse(guard)) {
      tracking.syncAnalysisTask(status, projectId);
    }
    return status;
  },

  getBatchChapterAnalysisStatus: async (chapterIds: string[], projectId?: string) => {
    const response = await transport.getBatchChapterAnalysisStatus(chapterIds);
    Object.values(response.items).forEach((status) => {
      tracking.syncAnalysisTask(status, projectId);
    });
    return response;
  },

  triggerChapterAnalysis: async (chapterId: string, projectId?: string) => {
    const created = await transport.triggerChapterAnalysis(chapterId);
    const now = new Date().toISOString();
    tracking.syncTaskUpdate({
      task_id: created.task_id,
      task_type: 'chapter_analysis',
      project_id: projectId,
      status: 'pending',
      progress: 0,
      message: created.message || 'Chapter analysis task created',
      stage_code: 'analysis',
      execution_mode: 'interactive',
      checkpoint: { chapter_id: chapterId },
      created_at: now,
      updated_at: now,
    });
    return created;
  },
});
