export interface RestorableBackgroundTaskCandidate {
  task_id: string;
  progress?: number | null;
  message?: string | null;
  created_at?: string | null;
  updated_at?: string | null;
}

export interface LocalRestorableBackgroundTask {
  taskId: string;
  progress?: number | null;
  message?: string | null;
}

export interface RestoreTaskPayload {
  taskId: string;
  progress?: number | null;
  message?: string | null;
}

export interface RestorableBackgroundTaskPollingPort<
  TTask extends RestorableBackgroundTaskCandidate,
> {
  listActiveTasks: (projectId: string, limit: number) => Promise<TTask[]>;
  getLocalActiveTask: () => LocalRestorableBackgroundTask | null;
  isMatchingTask: (task: TTask) => boolean;
  onRestoreTask: (payload: RestoreTaskPayload) => void;
  removeLocalTask: (taskId: string) => void;
  startPolling: (taskId: string) => () => void;
  reportRestoreError: (error: unknown) => void;
}

export interface RestorableBackgroundTaskPollingRuntime {
  currentTaskIdRef: { current: string | null };
  synchronize: (options: {
    projectId?: string | null;
    canRestore: boolean;
    restoreListLimit: number;
  }) => Promise<void>;
  startTaskPolling: (taskId: string) => void;
  stopTaskPolling: () => void;
  dispose: () => void;
}

const taskTimestamp = (task: RestorableBackgroundTaskCandidate): number => {
  const value = task.updated_at || task.created_at;
  const timestamp = value ? new Date(value).getTime() : 0;
  return Number.isFinite(timestamp) ? timestamp : 0;
};

export const createRestorableBackgroundTaskPollingRuntime = <
  TTask extends RestorableBackgroundTaskCandidate,
>(
  port: RestorableBackgroundTaskPollingPort<TTask>,
): RestorableBackgroundTaskPollingRuntime => {
  const currentTaskIdRef = { current: null as string | null };
  const restoreRequests = new Map<string, {
    generation: number;
    promise: Promise<void>;
  }>();
  let activeScope: string | null = null;
  let scopeGeneration = 0;
  let pollingStop: (() => void) | null = null;

  const stopTaskPolling = () => {
    pollingStop?.();
    pollingStop = null;
  };

  const startTaskPolling = (taskId: string) => {
    stopTaskPolling();
    currentTaskIdRef.current = taskId;
    pollingStop = port.startPolling(taskId);
  };

  const resetScope = (nextScope: string | null) => {
    if (activeScope === nextScope) {
      return;
    }
    scopeGeneration += 1;
    activeScope = nextScope;
    stopTaskPolling();
    currentTaskIdRef.current = null;
  };

  const isCurrentScope = (projectId: string, generation: number) => (
    activeScope === projectId
    && scopeGeneration === generation
  );

  const restoreLocalTask = (
    projectId: string,
    generation: number,
    payload: RestoreTaskPayload,
  ) => {
    if (
      !isCurrentScope(projectId, generation)
      || currentTaskIdRef.current === payload.taskId
      || pollingStop
    ) {
      return;
    }
    port.onRestoreTask(payload);
    startTaskPolling(payload.taskId);
  };

  const synchronize = async ({
    projectId,
    canRestore,
    restoreListLimit,
  }: {
    projectId?: string | null;
    canRestore: boolean;
    restoreListLimit: number;
  }): Promise<void> => {
    const scope = projectId || null;
    resetScope(scope);
    if (!scope || !canRestore || currentTaskIdRef.current || pollingStop) {
      return;
    }

    const generation = scopeGeneration;
    const existingRequest = restoreRequests.get(scope);
    if (existingRequest?.generation === generation) {
      return existingRequest.promise;
    }

    const request = (async () => {
      try {
        const tasks = await port.listActiveTasks(scope, restoreListLimit);
        if (!isCurrentScope(scope, generation)) {
          return;
        }

        const activeTask = [...tasks]
          .filter(port.isMatchingTask)
          .sort((left, right) => taskTimestamp(right) - taskTimestamp(left))[0];
        if (activeTask) {
          restoreLocalTask(scope, generation, {
            taskId: activeTask.task_id,
            progress: activeTask.progress,
            message: activeTask.message,
          });
          return;
        }

        const localTask = port.getLocalActiveTask();
        if (localTask?.taskId) {
          port.removeLocalTask(localTask.taskId);
        }
      } catch (error) {
        if (!isCurrentScope(scope, generation)) {
          return;
        }
        port.reportRestoreError(error);
        const localTask = port.getLocalActiveTask();
        if (localTask) {
          restoreLocalTask(scope, generation, {
            taskId: localTask.taskId,
            progress: localTask.progress,
            message: localTask.message,
          });
        }
      }
    })().finally(() => {
      if (restoreRequests.get(scope)?.promise === request) {
        restoreRequests.delete(scope);
      }
    });
    restoreRequests.set(scope, { generation, promise: request });
    return request;
  };

  const dispose = () => {
    scopeGeneration += 1;
    activeScope = null;
    stopTaskPolling();
    currentTaskIdRef.current = null;
    restoreRequests.clear();
  };

  return {
    currentTaskIdRef,
    synchronize,
    startTaskPolling,
    stopTaskPolling,
    dispose,
  };
};
