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
  getActiveBatchGenerateTask: (projectId: string, isCurrent: () => boolean) => Promise<BatchGenerationActiveTaskLookup>;
  reportError: (error: unknown) => void;
  showRestoredMessage: () => void;
}

export interface BatchGenerationRestoreRuntime {
  restoreActiveTask: (options: BatchGenerationRestoreOptions) => Promise<void>;
}

export const createBatchGenerationRestoreRuntime = (
  port: BatchGenerationRestorePort,
): BatchGenerationRestoreRuntime => {
  // 仅合并仍属于同一活动页面的请求。切走再回来时必须重新查询。
  const pending = new Map<string, {
    request: Promise<BatchGenerationActiveTaskLookup>;
    owner: BatchGenerationRestoreOptions;
  }>();

  const restoreActiveTask = async (options: BatchGenerationRestoreOptions): Promise<void> => {
    const { projectId } = options;
    let entry = pending.get(projectId);
    if (!entry?.owner.isRestoreSessionActive()) {
      const request = port.getActiveBatchGenerateTask(projectId, () => (
        pending.get(projectId) === entry && entry?.owner.isRestoreSessionActive() === true
      ));
      entry = { request, owner: options };
      pending.set(projectId, entry);
    } else {
      entry.owner = options;
    }

    const ownsRequest = () => pending.get(projectId) === entry && entry.owner === options;
    let data: BatchGenerationActiveTaskLookup;
    try {
      data = await entry.request;
      if (!ownsRequest() || !options.isRestoreSessionActive() || !data.has_active_task || !data.task) return;
    } catch (error) {
      if (ownsRequest() && options.isRestoreSessionActive()) port.reportError(error);
      return;
    } finally {
      if (ownsRequest()) pending.delete(projectId);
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
