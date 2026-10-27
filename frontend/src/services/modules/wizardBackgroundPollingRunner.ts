import type { SSEClientOptions } from '../../utils/sseClient';
import { startSerialPolling } from '../../utils/serialPolling';
import type { BackgroundTaskStatus } from './backgroundTaskTypes';

interface WizardBackgroundTaskCreateRequest {
  task_type: BackgroundTaskStatus['task_type'];
  project_id?: string;
  payload?: Record<string, unknown>;
}

export interface WizardBackgroundTaskClient {
  createTask: (request: WizardBackgroundTaskCreateRequest) => Promise<BackgroundTaskStatus>;
  getTaskStatus: (taskId: string) => Promise<BackgroundTaskStatus>;
  subscribeTaskStream: (
    taskId: string,
    options: Pick<SSEClientOptions, 'onChunk' | 'onReasoningChunk'>,
  ) => () => void;
}

export const runBackgroundTaskWithPollingClient = async <T>(
  taskType: BackgroundTaskStatus['task_type'],
  projectId: string | undefined,
  payload: Record<string, unknown>,
  options: SSEClientOptions<T> | undefined,
  taskApi: WizardBackgroundTaskClient,
): Promise<T> => {
  const createPayload: WizardBackgroundTaskCreateRequest = {
    task_type: taskType,
    payload,
  };
  if (projectId) {
    createPayload.project_id = projectId;
  }

  const createdTask = await taskApi.createTask(createPayload);

  options?.onTaskCreated?.(createdTask.task_id);
  options?.onProgress?.('Background task created', 0, 'processing');

  const stopTaskStream = (options?.onChunk || options?.onReasoningChunk)
    ? taskApi.subscribeTaskStream(createdTask.task_id, {
        onChunk: options.onChunk,
        onReasoningChunk: options.onReasoningChunk,
      })
    : null;

  return new Promise<T>((resolve, reject) => {
    let stopRuntime: (() => void) | null = null;
    let streamStopped = false;
    let settled = false;

    const stopPolling = () => {
      stopRuntime?.();
      stopRuntime = null;
      if (!streamStopped) {
        streamStopped = true;
        stopTaskStream?.();
      }
    };

    const rejectOnce = (error: unknown) => {
      if (settled) return;
      settled = true;
      stopPolling();
      reject(error);
    };

    const notifyErrorAndReject = (error: unknown, fallback: string) => {
      const errorMessage = error instanceof Error ? error.message : fallback;
      try {
        options?.onError?.(errorMessage);
      } catch (callbackError: unknown) {
        rejectOnce(callbackError);
        return;
      }
      rejectOnce(error);
    };

    const poll = async (isOwnerActive: () => boolean) => {
      let task: BackgroundTaskStatus;
      try {
        task = await taskApi.getTaskStatus(createdTask.task_id);
      } catch (error: unknown) {
        if (!isOwnerActive()) return;
        notifyErrorAndReject(error, 'Failed to poll task status');
        return;
      }
      if (!isOwnerActive()) return;

      try {
        options?.onProgress?.(task.message || '', task.progress || 0, task.status);

        if (task.status === 'completed') {
          stopPolling();
          if (task.result !== undefined && task.result !== null) {
            options?.onResult?.(task.result as T);
          }
          options?.onComplete?.();
          settled = true;
          resolve((task.result as T) ?? (true as T));
          return;
        }

        if (task.status === 'failed') {
          stopPolling();
          const errorMsg = task.error || task.message || 'Background task failed';
          notifyErrorAndReject(new Error(errorMsg), errorMsg);
          return;
        }

        if (task.status === 'cancelled') {
          stopPolling();
          const errorMsg = task.message || 'Background task cancelled';
          options?.onCancelled?.(errorMsg);
          const cancelledError = new Error(errorMsg) as Error & { code?: string };
          cancelledError.name = 'TaskCancelledError';
          cancelledError.code = 'TASK_CANCELLED';
          rejectOnce(cancelledError);
          return;
        }
      } catch (error: unknown) {
        rejectOnce(error);
      }
    };

    stopRuntime = startSerialPolling(poll, { intervalMs: 1500 });
  });
};

export const createBackgroundTaskPollingRunner = (taskApi: WizardBackgroundTaskClient) => (
  <T>(
    taskType: BackgroundTaskStatus['task_type'],
    projectId: string | undefined,
    payload: Record<string, unknown>,
    options?: SSEClientOptions<T>,
  ) => runBackgroundTaskWithPollingClient(taskType, projectId, payload, options, taskApi)
);
