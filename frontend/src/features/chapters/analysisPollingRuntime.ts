import type { AnalysisTask } from '../../types';
import { MAX_CONSECUTIVE_TASK_POLL_ERRORS } from '../../utils/taskPolling';
import {
  startSerialPolling,
  type SerialPollingOptions,
} from '../../utils/serialPolling';

export interface ChapterAnalysisPollingOperations {
  pollTask: (isOwnerActive: () => boolean) => Promise<AnalysisTask>;
  isRetrying: (task: AnalysisTask) => boolean;
  isCancelledError: (error: unknown) => boolean;
  onTask: (task: AnalysisTask) => void;
  onMissingTask: () => void;
  onCompleted: (task: AnalysisTask, isOwnerActive: () => boolean) => Promise<void>;
  onFailed: (task: AnalysisTask) => void;
  onPollingError: (error: unknown, exhausted: boolean) => void;
}

export type ChapterAnalysisPollingOptions = Partial<Pick<
  SerialPollingOptions,
  'now' | 'timer'
>> & {
  intervalMs?: number;
  maxConsecutiveErrors?: number;
  stopOnMissingTask?: boolean;
};

export const startChapterAnalysisPolling = (
  operations: ChapterAnalysisPollingOperations,
  options: ChapterAnalysisPollingOptions = {},
): (() => void) => {
  const maxConsecutiveErrors = options.maxConsecutiveErrors
    ?? MAX_CONSECUTIVE_TASK_POLL_ERRORS;
  let consecutiveErrors = 0;
  let stop: () => void = () => undefined;

  const reportPollingError = (error: unknown, exhausted: boolean) => {
    try {
      operations.onPollingError(error, exhausted);
    } finally {
      if (exhausted) stop();
    }
  };

  const poll = async (isOwnerActive: () => boolean) => {
    let task: AnalysisTask;
    try {
      task = await operations.pollTask(isOwnerActive);
    } catch (error: unknown) {
      if (!isOwnerActive() || operations.isCancelledError(error)) return;

      consecutiveErrors += 1;
      reportPollingError(error, consecutiveErrors >= maxConsecutiveErrors);
      return;
    }

    if (!isOwnerActive()) return;
    consecutiveErrors = 0;

    try {
      if (task.status === 'none' || !task.has_task) {
        operations.onMissingTask();
        if (options.stopOnMissingTask) stop();
        return;
      }

      operations.onTask(task);
      if (task.status === 'completed') {
        await operations.onCompleted(task, isOwnerActive);
        stop();
        return;
      }

      if (task.status === 'failed' && !operations.isRetrying(task)) {
        operations.onFailed(task);
        stop();
      }
    } catch (error: unknown) {
      reportPollingError(error, true);
    }
  };

  stop = startSerialPolling(poll, {
    intervalMs: options.intervalMs ?? 2000,
    now: options.now,
    timer: options.timer,
  });
  return stop;
};
