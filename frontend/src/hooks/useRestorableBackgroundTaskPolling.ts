import { useCallback, useEffect, useRef } from 'react';

import { trackedBackgroundTaskApi as backgroundTaskApi } from '../features/background-tasks/trackedClient';
import { removeBackgroundTaskFromStore } from '../features/background-tasks/storeSync';
import {
  createRestorableBackgroundTaskPollingRuntime,
  type RestoreTaskPayload,
} from '../features/background-tasks/restorablePollingRuntime';
import type { BackgroundTaskStatus } from '../services/modules/backgroundTasks';
import type { TrackedBackgroundTask } from '../store/backgroundTasks';
import {
  startBackgroundTaskPolling,
  type PollableBackgroundTask,
} from '../utils/taskPolling';

type UseRestorableBackgroundTaskPollingOptions<TTask extends PollableBackgroundTask = BackgroundTaskStatus> = {
  projectId?: string | null;
  activeTrackedTask?: TrackedBackgroundTask | null;
  getActiveTrackedTask?: () => TrackedBackgroundTask | null;
  canRestore?: boolean;
  restoreListLimit?: number;
  isMatchingTask: (task: BackgroundTaskStatus) => boolean;
  onRestoreTask: (payload: RestoreTaskPayload) => void;
  createPollingOptions: (taskId: string) => {
    pollTask: (currentPollingTaskId: string) => Promise<TTask>;
    onTask?: (task: TTask) => void;
    onCompleted?: (task: TTask) => void;
    onFailed?: (task: TTask) => void;
    onCancelled?: (task: TTask) => void;
    onPollingError?: (error: unknown) => void;
  };
};

export const useRestorableBackgroundTaskPolling = <TTask extends PollableBackgroundTask = BackgroundTaskStatus>({
  projectId,
  activeTrackedTask = null,
  getActiveTrackedTask,
  canRestore = true,
  restoreListLimit = 20,
  isMatchingTask,
  onRestoreTask,
  createPollingOptions,
}: UseRestorableBackgroundTaskPollingOptions<TTask>) => {
  const latestOptionsRef = useRef({
    activeTrackedTask,
    createPollingOptions,
    getActiveTrackedTask,
    isMatchingTask,
    onRestoreTask,
  });
  const lifecycleGenerationRef = useRef(0);
  latestOptionsRef.current = {
    activeTrackedTask,
    createPollingOptions,
    getActiveTrackedTask,
    isMatchingTask,
    onRestoreTask,
  };

  const runtimeRef = useRef<ReturnType<typeof createRestorableBackgroundTaskPollingRuntime<BackgroundTaskStatus>> | null>(null);
  if (!runtimeRef.current) {
    runtimeRef.current = createRestorableBackgroundTaskPollingRuntime<BackgroundTaskStatus>({
      listActiveTasks: async (targetProjectId, limit) => {
        const response = await backgroundTaskApi.listTasks({
          project_id: targetProjectId,
          active_only: true,
          limit,
        });
        return response.items || [];
      },
      getLocalActiveTask: () => (
        latestOptionsRef.current.getActiveTrackedTask?.()
        ?? latestOptionsRef.current.activeTrackedTask
        ?? null
      ),
      isMatchingTask: (task) => latestOptionsRef.current.isMatchingTask(task),
      onRestoreTask: (payload) => latestOptionsRef.current.onRestoreTask(payload),
      removeLocalTask: removeBackgroundTaskFromStore,
      startPolling: (taskId) => startBackgroundTaskPolling(
        taskId,
        latestOptionsRef.current.createPollingOptions(taskId),
      ),
      reportRestoreError: (error) => console.error('恢复后台任务失败:', error),
    });
  }
  const runtime = runtimeRef.current;
  const currentTaskIdRef = runtime.currentTaskIdRef;
  const resolvedTrackedTask = getActiveTrackedTask?.() ?? activeTrackedTask;
  const localRestoreRevision = resolvedTrackedTask
    ? `${resolvedTrackedTask.taskId}:${resolvedTrackedTask.updatedAt}`
    : '';

  const stopTaskPolling = useCallback(() => {
    runtime.stopTaskPolling();
  }, [runtime]);

  const startTaskPolling = useCallback((taskId: string) => {
    runtime.startTaskPolling(taskId);
  }, [runtime]);

  useEffect(() => {
    lifecycleGenerationRef.current += 1;
    return () => {
      const cleanupGeneration = ++lifecycleGenerationRef.current;
      queueMicrotask(() => {
        if (lifecycleGenerationRef.current === cleanupGeneration) {
          runtime.dispose();
        }
      });
    };
  }, [runtime]);

  useEffect(() => {
    void runtime.synchronize({
      projectId,
      canRestore,
      restoreListLimit,
    });
  }, [
    canRestore,
    localRestoreRevision,
    projectId,
    restoreListLimit,
    runtime,
  ]);

  return {
    currentTaskIdRef,
    startTaskPolling,
    stopTaskPolling,
  };
};
