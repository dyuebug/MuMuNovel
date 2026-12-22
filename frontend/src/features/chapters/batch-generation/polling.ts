import { message } from 'antd';

import { trackedChapterBatchTaskApi } from './trackedClient';
import {
  createBatchGenerationPollingRuntime,
  type BatchGenerationPollingSession,
  type StartBatchGenerationPollingOptions,
} from './pollingRuntime';

export type { BatchGenerationPollingSession } from './pollingRuntime';

type IdleCallbackWindow = Window & typeof globalThis & {
  requestIdleCallback?: (callback: IdleRequestCallback, options?: IdleRequestOptions) => number;
  cancelIdleCallback?: (handle: number) => void;
};

const scheduleNonUrgentRefresh = (callback: () => void): (() => void) => {
  const windowWithIdleCallback = window as IdleCallbackWindow;
  if (typeof windowWithIdleCallback.requestIdleCallback === 'function') {
    const handle = windowWithIdleCallback.requestIdleCallback(callback, { timeout: 400 });
    return () => windowWithIdleCallback.cancelIdleCallback?.(handle);
  }
  const handle = window.setTimeout(callback, 96);
  return () => window.clearTimeout(handle);
};

const startDefaultBatchGenerationPolling = createBatchGenerationPollingRuntime({
  getStatus: (taskId, projectId, isCurrent) => (
    trackedChapterBatchTaskApi.getBatchGenerateStatus(taskId, projectId, isCurrent)
  ),
  timer: {
    setTimeout: (callback, delayMs) => window.setTimeout(callback, delayMs),
    clearTimeout: (handle) => window.clearTimeout(handle),
  },
  scheduleNonUrgentRefresh,
  showMessage: (type, content) => message[type](content),
  reportError: (context, error) => console.error(context, error),
});

export const startBatchGenerationPolling = (
  options: StartBatchGenerationPollingOptions,
): BatchGenerationPollingSession => startDefaultBatchGenerationPolling(options);
