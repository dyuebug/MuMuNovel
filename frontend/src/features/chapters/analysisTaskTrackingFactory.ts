import type { BackgroundTaskUpdate } from '../../services/modules/backgroundTaskTypes';
import type { AnalysisTask } from '../../types';

export interface PendingChapterAnalysisTaskInput {
  taskId: string;
  chapterId: string;
  projectId?: string;
}

export type ChapterAnalysisTaskTrackingPort = (
  task: AnalysisTask,
  projectId?: string,
) => BackgroundTaskUpdate | null;

export const createPendingChapterAnalysisTaskTracker = (
  tracking: ChapterAnalysisTaskTrackingPort,
) => ({ taskId, chapterId, projectId }: PendingChapterAnalysisTaskInput): AnalysisTask => {
  const task: AnalysisTask = {
    has_task: true,
    task_id: taskId,
    chapter_id: chapterId,
    status: 'pending',
    progress: 0,
  };
  tracking(task, projectId);
  return task;
};
