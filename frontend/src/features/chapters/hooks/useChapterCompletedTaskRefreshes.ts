import { useCallback } from 'react';

import {
  createCompletedTaskRefreshRegistration,
} from '../../background-tasks/completedTaskRefresh';
import { useDeferredCompletedTaskRefresh } from '../../background-tasks/hooks/useDeferredCompletedTaskRefresh';
import { useBackgroundTaskStore, type TrackedBackgroundTask } from '../../../store/backgroundTasks';
import { loadProjectChapters } from '../queries';
import type { Chapter } from '../../../types';

const CHAPTER_BATCH_TASK_REFRESH_KEY_PREFIX = 'background-task-refresh:chapters-batch:';
const CHAPTER_SINGLE_TASK_REFRESH_KEY_PREFIX = 'background-task-refresh:chapters-single:';
const COMPLETED_TASK_REFRESH_RETRY_DELAY_MS = 2000;
const NON_URGENT_REFRESH_DELAY_MS = 96;
const chapterBatchTaskRefreshRegistration = createCompletedTaskRefreshRegistration<TrackedBackgroundTask>(
  CHAPTER_BATCH_TASK_REFRESH_KEY_PREFIX,
  (task) => task.taskType === 'chapters_batch_generate',
);
const chapterSingleTaskRefreshRegistration = createCompletedTaskRefreshRegistration<TrackedBackgroundTask>(
  CHAPTER_SINGLE_TASK_REFRESH_KEY_PREFIX,
  (task) => task.taskType === 'chapter_single_generate',
  (task) => [
    typeof task.checkpoint?.chapter_id === 'string' ? task.checkpoint.chapter_id : '',
  ],
);

type IdleCallbackWindow = Window & typeof globalThis & {
  requestIdleCallback?: (callback: IdleRequestCallback, options?: IdleRequestOptions) => number;
  cancelIdleCallback?: (handle: number) => void;
};

const scheduleNonUrgentChapterRefresh = (callback: () => void): (() => void) => {
  const windowWithIdleCallback = window as IdleCallbackWindow;

  if (typeof windowWithIdleCallback.requestIdleCallback === 'function') {
    const idleHandle = windowWithIdleCallback.requestIdleCallback(callback, { timeout: 400 });
    return () => {
      windowWithIdleCallback.cancelIdleCallback?.(idleHandle);
    };
  }

  const timerId = window.setTimeout(callback, NON_URGENT_REFRESH_DELAY_MS);
  return () => {
    window.clearTimeout(timerId);
  };
};

const selectLatestCompletedBatchRefreshTaskSignature = (
  tasks: Record<string, TrackedBackgroundTask>,
  projectId?: string | null,
): string => chapterBatchTaskRefreshRegistration.selectSignature(tasks, projectId);

const selectLatestCompletedSingleRefreshTaskSignature = (
  tasks: Record<string, TrackedBackgroundTask>,
  projectId?: string | null,
): string => chapterSingleTaskRefreshRegistration.selectSignature(tasks, projectId);

interface UseChapterCompletedTaskRefreshesOptions {
  batchGenerating: boolean;
  batchTaskId?: string | null;
  currentProjectId?: string | null;
  loadAnalysisTasks: (chapters?: Chapter[]) => Promise<void>;
  refreshChapterAnalysisTask: (chapterId: string) => Promise<void>;
  reloadCurrentProject: () => Promise<void>;
  singleGenerationOverlayLoading: boolean;
}

export const useChapterCompletedTaskRefreshes = ({
  batchGenerating,
  batchTaskId,
  currentProjectId,
  loadAnalysisTasks,
  refreshChapterAnalysisTask,
  reloadCurrentProject,
  singleGenerationOverlayLoading,
}: UseChapterCompletedTaskRefreshesOptions) => {
  const latestCompletedBatchRefreshTaskSignature = useBackgroundTaskStore(
    useCallback(
      (state) => selectLatestCompletedBatchRefreshTaskSignature(state.tasks, currentProjectId),
      [currentProjectId],
    ),
  );
  const latestCompletedSingleRefreshTaskSignature = useBackgroundTaskStore(
    useCallback(
      (state) => selectLatestCompletedSingleRefreshTaskSignature(state.tasks, currentProjectId),
      [currentProjectId],
    ),
  );

  useDeferredCompletedTaskRefresh({
    enabled: Boolean(currentProjectId && !batchGenerating && !batchTaskId),
    marker: chapterBatchTaskRefreshRegistration.marker,
    signature: latestCompletedBatchRefreshTaskSignature,
    retryDelayMs: COMPLETED_TASK_REFRESH_RETRY_DELAY_MS,
    schedule: scheduleNonUrgentChapterRefresh,
    refreshPrimary: () => loadProjectChapters(currentProjectId ?? undefined, {
      silent: true,
      throwOnError: true,
    }),
    refreshSecondary: (latestChapters) => Promise.all([
      loadAnalysisTasks(latestChapters),
      reloadCurrentProject(),
    ]),
    onPrimaryError: (error) => console.error('刷新批量生成后的章节数据失败:', error),
    onSecondaryError: (error) => console.error('批量生成完成后刷新分析或项目信息失败:', error),
  });

  useDeferredCompletedTaskRefresh({
    enabled: Boolean(currentProjectId && !singleGenerationOverlayLoading),
    marker: chapterSingleTaskRefreshRegistration.marker,
    signature: latestCompletedSingleRefreshTaskSignature,
    retryDelayMs: COMPLETED_TASK_REFRESH_RETRY_DELAY_MS,
    schedule: scheduleNonUrgentChapterRefresh,
    refreshPrimary: () => loadProjectChapters(currentProjectId ?? undefined, {
      silent: true,
      throwOnError: true,
    }),
    refreshSecondary: (latestChapters, { signatureParts }) => Promise.all([
      signatureParts[0]
        ? refreshChapterAnalysisTask(signatureParts[0])
        : loadAnalysisTasks(latestChapters),
      reloadCurrentProject(),
    ]),
    onPrimaryError: (error) => console.error('刷新单章生成后的章节数据失败:', error),
    onSecondaryError: (error) => console.error('单章生成完成后刷新分析或项目信息失败:', error),
  });
};
