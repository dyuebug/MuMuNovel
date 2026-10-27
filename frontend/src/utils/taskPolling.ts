import type { SSEClientOptions } from './sseClient';
import { startSerialPolling, type SerialPollingTimer } from './serialPolling';

export const MAX_CONSECUTIVE_TASK_POLL_ERRORS = 3;

export interface PollableBackgroundTask {
  task_id: string;
  status: 'pending' | 'running' | 'completed' | 'failed' | 'cancelled';
  progress: number;
  message: string;
  result?: Record<string, unknown> | null;
  error?: string | null;
}

interface WaitForBackgroundTaskCompletionOptions<
  TTask extends PollableBackgroundTask,
  TResult,
> {
  pollTask: (taskId: string) => Promise<TTask>;
  sseOptions?: SSEClientOptions<TResult>;
  pollIntervalMs?: number;
  progressMessage?: string;
  initialStatus?: string;
  failureFallbackMessage?: string;
  cancelledFallbackMessage?: string;
  pollErrorFallbackMessage?: string;
  createPollError?: (error: unknown, fallbackMessage: string) => Error;
  resolveValue?: (task: TTask) => TResult;
  now?: () => number;
  timer?: SerialPollingTimer;
}

interface StartBackgroundTaskPollingOptions<TTask extends PollableBackgroundTask> {
  pollTask: (taskId: string) => Promise<TTask>;
  pollIntervalMs?: number;
  maxConsecutiveErrors?: number;
  onTask?: (task: TTask) => void;
  onCompleted?: (task: TTask) => void;
  onFailed?: (task: TTask) => void;
  onCancelled?: (task: TTask) => void;
  onPollingError?: (error: unknown) => void;
  now?: () => number;
  timer?: SerialPollingTimer;
}

const hasTerminalResult = (task: Pick<PollableBackgroundTask, 'result'>) => (
  task.result !== undefined && task.result !== null
);

export const formatBackgroundTaskError = (
  error?: string | null,
  message?: string | null,
  fallback = '任务执行失败'
): string => {
  const normalizedError = typeof error === 'string' ? error.trim() : '';
  if (normalizedError === 'task_missing') {
    return '后台任务不存在或已被清理';
  }

  const normalizedMessage = typeof message === 'string' ? message.trim() : '';
  return normalizedError || normalizedMessage || fallback;
};

export const waitForBackgroundTaskCompletion = <
  TTask extends PollableBackgroundTask,
  TResult = TTask['result'] | true,
>(
  task: TTask,
  {
    pollTask,
    sseOptions,
    pollIntervalMs = 1500,
    progressMessage = '正在同步状态',
    initialStatus = task.status,
    failureFallbackMessage = '任务执行失败',
    cancelledFallbackMessage = '任务已取消',
    pollErrorFallbackMessage = '任务状态轮询失败',
    createPollError = (error, fallbackMessage) => (
      error instanceof Error ? error : new Error(fallbackMessage)
    ),
    resolveValue = (latestTask) => ((latestTask.result as TResult) ?? (true as TResult)),
    now,
    timer,
  }: WaitForBackgroundTaskCompletionOptions<TTask, TResult>
): Promise<TResult> => {
  return new Promise<TResult>((resolve, reject) => {
    let consecutivePollErrors = 0;
    let settled = false;
    let stopRuntime: () => void = () => undefined;

    const stopPolling = () => {
      stopRuntime();
    };

    const rejectOnce = (error: unknown, notify?: () => void) => {
      if (settled) return;
      settled = true;
      stopPolling();
      try {
        notify?.();
      } catch (callbackError) {
        reject(callbackError);
        return;
      }
      reject(error);
    };

    const resolveWithTaskResult = (latestTask: TTask) => {
      if (settled) return;
      settled = true;
      stopPolling();
      try {
        if (hasTerminalResult(latestTask)) {
          sseOptions?.onResult?.(latestTask.result as TResult);
        }
        sseOptions?.onComplete?.();
        resolve(resolveValue(latestTask));
      } catch (callbackError) {
        reject(callbackError);
      }
    };

    const poll = async (isOwnerActive: () => boolean) => {
      let latestTask: TTask;
      try {
        latestTask = await pollTask(task.task_id);
      } catch (error) {
        if (!isOwnerActive() || settled) return;
        consecutivePollErrors += 1;
        if (consecutivePollErrors < MAX_CONSECUTIVE_TASK_POLL_ERRORS) return;

        let pollError: Error;
        try {
          pollError = createPollError(error, pollErrorFallbackMessage);
        } catch (createError) {
          rejectOnce(createError);
          return;
        }
        rejectOnce(pollError, () => {
          sseOptions?.onError?.(pollError.message || pollErrorFallbackMessage);
        });
        return;
      }

      if (!isOwnerActive() || settled) return;
      consecutivePollErrors = 0;
      try {
        sseOptions?.onProgress?.(latestTask.message || '', latestTask.progress || 0, latestTask.status);
      } catch (callbackError) {
        rejectOnce(callbackError);
        return;
      }

      if (latestTask.status === 'completed' || hasTerminalResult(latestTask)) {
        resolveWithTaskResult(latestTask);
        return;
      }

      if (latestTask.status === 'failed') {
        const errorMessage = formatBackgroundTaskError(
          latestTask.error,
          latestTask.message,
          failureFallbackMessage,
        );
        rejectOnce(new Error(errorMessage), () => {
          sseOptions?.onError?.(errorMessage);
        });
        return;
      }

      if (latestTask.status === 'cancelled') {
        const errorMessage = latestTask.message || cancelledFallbackMessage;
        const cancelledError = new Error(errorMessage) as Error & { code?: string };
        cancelledError.name = 'TaskCancelledError';
        cancelledError.code = 'TASK_CANCELLED';
        rejectOnce(cancelledError, () => {
          sseOptions?.onCancelled?.(errorMessage);
        });
      }
    };

    try {
      sseOptions?.onTaskCreated?.(task.task_id);
      sseOptions?.onProgress?.(task.message || progressMessage, task.progress || 0, initialStatus);
    } catch (callbackError) {
      settled = true;
      reject(callbackError);
      return;
    }

    stopRuntime = startSerialPolling(poll, {
      intervalMs: pollIntervalMs,
      scheduleMode: 'fixed-delay',
      now,
      timer,
      onError: rejectOnce,
    });
  });
};

export const startBackgroundTaskPolling = <TTask extends PollableBackgroundTask>(
  taskId: string,
  {
    pollTask,
    pollIntervalMs = 1500,
    maxConsecutiveErrors = MAX_CONSECUTIVE_TASK_POLL_ERRORS,
    onTask,
    onCompleted,
    onFailed,
    onCancelled,
    onPollingError,
    now,
    timer,
  }: StartBackgroundTaskPollingOptions<TTask>
): (() => void) => {
  let stopped = false;
  let consecutivePollErrors = 0;
  let stopRuntime: () => void = () => undefined;

  const stop = () => {
    if (stopped) return;
    stopped = true;
    stopRuntime();
  };

  const stopWithPollingError = (error: unknown) => {
    stop();
    onPollingError?.(error);
  };

  const poll = async (isOwnerActive: () => boolean) => {
    let task: TTask;
    try {
      task = await pollTask(taskId);
    } catch (error) {
      if (!isOwnerActive() || stopped) return;
      consecutivePollErrors += 1;
      if (consecutivePollErrors < maxConsecutiveErrors) return;
      stopWithPollingError(error);
      return;
    }

    if (!isOwnerActive() || stopped) return;
    consecutivePollErrors = 0;
    try {
      onTask?.(task);
    } catch (callbackError) {
      stopWithPollingError(callbackError);
      return;
    }

    if (task.status === 'completed') {
      stop();
      try {
        onCompleted?.(task);
      } catch (callbackError) {
        onPollingError?.(callbackError);
      }
      return;
    }

    if (task.status === 'failed') {
      stop();
      try {
        onFailed?.(task);
      } catch (callbackError) {
        onPollingError?.(callbackError);
      }
      return;
    }

    if (task.status === 'cancelled') {
      stop();
      try {
        onCancelled?.(task);
      } catch (callbackError) {
        onPollingError?.(callbackError);
      }
    }
  };

  stopRuntime = startSerialPolling(poll, {
    intervalMs: pollIntervalMs,
    scheduleMode: 'fixed-delay',
    now,
    timer,
  });
  if (stopped) stopRuntime();
  return stop;
};
