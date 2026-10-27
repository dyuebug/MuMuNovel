import { chapterApi } from '../../../services/modules/chapters';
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
  getTaskStatus: (taskId, projectId) => (
    trackedChapterSingleTaskApi.getSingleGenerateTaskStatus(taskId, projectId)
  ),
  getChapter: chapterApi.getChapter,
  getCandidateDraft: chapterApi.getCandidateDraft,
  fetchStream: (url, init) => fetch(url, init),
  wait: (milliseconds) => new Promise((resolve) => window.setTimeout(resolve, milliseconds)),
  getTrackedCancellationMessage: getTrackedChapterTaskCancellationMessage,
  scheduleRefresh: scheduleNonUrgentGenerationDataRefresh,
});

export const startDefaultChapterGenerationWorkflow = (
  options: GenerateChapterContentStreamOptions,
) => startChapterGenerationWorkflow(options, defaultChapterGenerationRuntimePort);
