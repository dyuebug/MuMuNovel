import {
  buildBatchProgressState,
  type BatchProgressSource,
} from './progressProjection';
import type { BatchProgressState, BatchTaskMeta } from './types';

export interface BatchGenerationRestorableTask extends BatchProgressSource {
  batch_id: string;
}

export interface BatchGenerationActiveTaskLookup {
  has_active_task: boolean;
  task: BatchGenerationRestorableTask | null;
}

export interface BatchGenerationRestoreOptions {
  projectId: string;
  getPersistedTaskMeta: (taskId: string, projectId?: string) => BatchTaskMeta | undefined;
  rememberTaskMeta: (taskId: string, meta: BatchTaskMeta) => void;
  setBatchTaskId: (taskId: string | null) => void;
  setBatchProgress: (progress: BatchProgressState | null) => void;
  setBatchGenerating: (value: boolean) => void;
  setBatchGenerateVisible: (value: boolean) => void;
  startBatchPolling: (taskId: string) => void;
  isRestoreSessionActive: () => boolean;
}

export interface BatchGenerationRestorePort {
  getActiveBatchGenerateTask: (projectId: string) => Promise<BatchGenerationActiveTaskLookup>;
  reportError: (error: unknown) => void;
  showRestoredMessage: () => void;
}

export interface BatchGenerationRestoreRuntime {
  restoreActiveTask: (options: BatchGenerationRestoreOptions) => Promise<void>;
}

export const createBatchGenerationRestoreRuntime = (
  port: BatchGenerationRestorePort,
): BatchGenerationRestoreRuntime => {
  const restoreRequests = new Map<string, Promise<BatchGenerationActiveTaskLookup>>();
  const restoreGenerations = new Map<string, number>();

  const isLatestRestore = (projectId: string, generation: number) => (
    restoreGenerations.get(projectId) === generation
  );

  const releaseGeneration = (projectId: string, generation: number) => {
    if (isLatestRestore(projectId, generation)) {
      restoreGenerations.delete(projectId);
    }
  };

  const restoreActiveTask = async (
    options: BatchGenerationRestoreOptions,
  ): Promise<void> => {
    const { projectId } = options;
    const restoreGeneration = (restoreGenerations.get(projectId) ?? 0) + 1;
    restoreGenerations.set(projectId, restoreGeneration);

    let restoreRequest = restoreRequests.get(projectId);
    if (!restoreRequest) {
      restoreRequest = port.getActiveBatchGenerateTask(projectId);
      restoreRequests.set(projectId, restoreRequest);
    }

    let data: BatchGenerationActiveTaskLookup;
    try {
      data = await restoreRequest;
    } catch (error) {
      if (isLatestRestore(projectId, restoreGeneration)) {
        releaseGeneration(projectId, restoreGeneration);
        if (options.isRestoreSessionActive()) {
          port.reportError(error);
        }
      }
      return;
    } finally {
      if (restoreRequests.get(projectId) === restoreRequest) {
        restoreRequests.delete(projectId);
      }
    }

    const latest = isLatestRestore(projectId, restoreGeneration);
    if (latest) {
      releaseGeneration(projectId, restoreGeneration);
    }
    if (!latest || !options.isRestoreSessionActive() || !data.has_active_task || !data.task) {
      return;
    }

    const task = data.task;
    const persistedTaskMeta = options.getPersistedTaskMeta(task.batch_id, projectId);
    if (persistedTaskMeta) {
      options.rememberTaskMeta(task.batch_id, persistedTaskMeta);
    }

    options.setBatchTaskId(task.batch_id);
    options.setBatchProgress(buildBatchProgressState(task));
    options.setBatchGenerating(true);
    options.setBatchGenerateVisible(false);
    options.startBatchPolling(task.batch_id);
    port.showRestoredMessage();
  };

  return { restoreActiveTask };
};
