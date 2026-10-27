import type { BookImportTask } from '../../types';
import { MAX_CONSECUTIVE_TASK_POLL_ERRORS } from '../../utils/taskPolling';
import {
  startSerialPolling,
  type SerialPollingOptions,
} from '../../utils/serialPolling';

export interface BookImportTaskPollingOperations {
  pollTask: () => Promise<BookImportTask>;
  isCancelledError: (error: unknown) => boolean;
  isMissingTaskError: (error: unknown) => boolean;
  onTask: (task: BookImportTask) => void;
  onMissingTask: () => void;
  onPollingError: (error: unknown, exhausted: boolean) => void;
}

export type BookImportTaskPollingOptions = Partial<Pick<
  SerialPollingOptions,
  'now' | 'timer'
>> & {
  intervalMs?: number;
  maxConsecutiveErrors?: number;
};

export const startBookImportTaskPolling = (
  operations: BookImportTaskPollingOperations,
  options: BookImportTaskPollingOptions = {},
): (() => void) => {
  const intervalMs = options.intervalMs ?? 1500;
  const maxConsecutiveErrors = options.maxConsecutiveErrors
    ?? MAX_CONSECUTIVE_TASK_POLL_ERRORS;
  let consecutiveErrors = 0;
  let stop: () => void = () => undefined;

  const stopAfter = (callback: () => void) => {
    try {
      callback();
    } finally {
      stop();
    }
  };

  const poll = async (isOwnerActive: () => boolean) => {
    let task: BookImportTask;
    try {
      task = await operations.pollTask();
    } catch (error: unknown) {
      if (!isOwnerActive() || operations.isCancelledError(error)) return;
      if (operations.isMissingTaskError(error)) {
        stopAfter(operations.onMissingTask);
        return;
      }

      consecutiveErrors += 1;
      const exhausted = consecutiveErrors >= maxConsecutiveErrors;
      if (exhausted) {
        stopAfter(() => operations.onPollingError(error, true));
      } else {
        operations.onPollingError(error, false);
      }
      return;
    }

    if (!isOwnerActive()) return;
    consecutiveErrors = 0;
    try {
      operations.onTask(task);
    } catch (callbackError) {
      stopAfter(() => operations.onPollingError(callbackError, true));
    }
  };

  stop = startSerialPolling(poll, {
    intervalMs,
    initialDelayMs: intervalMs,
    scheduleMode: 'fixed-delay',
    now: options.now,
    timer: options.timer,
  });
  return stop;
};
