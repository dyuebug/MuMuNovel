import { fetchApi } from '../../../services/core/httpClient';
import { chapterApi } from '../../../services/modules/chapters';
import { claimBackgroundTaskPolling, releaseBackgroundTaskPolling } from '../../background-tasks/commands';
import { getTrackedChapterTaskCancellationMessage } from '../../background-tasks/queries';
import {
  startChapterGenerationWorkflow,
  type GenerateChapterContentStreamOptions,
} from './generationRuntime';
import { createChapterGenerationRuntimePort } from './generationRuntimePortFactory';
import { trackedChapterSingleTaskApi } from './trackedSingleTaskClient';

type IdleCallbackWindow = Window & typeof globalThis & {
  requestIdleCallback?: (callback: IdleRequestCallback, options?: IdleRequestOptions) => number;
};

const NON_URGENT_GENERATION_DATA_REFRESH_DELAY_MS = 96;

const scheduleNonUrgentGenerationDataRefresh = (callback: () => void) => {
  const windowWithIdleCallback = window as IdleCallbackWindow;
  if (typeof windowWithIdleCallback.requestIdleCallback === 'function') {
    windowWithIdleCallback.requestIdleCallback(callback, { timeout: 400 });
    return;
  }
  window.setTimeout(callback, NON_URGENT_GENERATION_DATA_REFRESH_DELAY_MS);
};

export const defaultChapterGenerationRuntimePort = createChapterGenerationRuntimePort({
  createTask: (chapterId, payload, projectId) => (
    trackedChapterSingleTaskApi.createSingleGenerateTask(chapterId, payload, projectId)
  ),
  getTaskStatus: (taskId, projectId, guard) => (
    trackedChapterSingleTaskApi.getSingleGenerateTaskStatus(taskId, projectId, () => (
      (guard?.() ?? true) && !getTrackedChapterTaskCancellationMessage(taskId)
    ))
  ),
  getChapter: chapterApi.getChapter,
  getCandidateDraft: chapterApi.getCandidateDraft,
  fetchStream: fetchApi,
  wait: (milliseconds) => new Promise((resolve) => window.setTimeout(resolve, milliseconds)),
  getTrackedCancellationMessage: getTrackedChapterTaskCancellationMessage,
  scheduleRefresh: scheduleNonUrgentGenerationDataRefresh,
});

let nextPollingOwner = 0;

export const startDefaultChapterGenerationWorkflow = async (
  options: GenerateChapterContentStreamOptions,
) => {
  const result = await startChapterGenerationWorkflow(options, defaultChapterGenerationRuntimePort);
  const owner = `chapter-single-session:${++nextPollingOwner}`;
  claimBackgroundTaskPolling(result.generation_task_id, owner);
  return {
    ...result,
    completion: result.completion.finally(() => releaseBackgroundTaskPolling(result.generation_task_id, owner)),
  };
};
