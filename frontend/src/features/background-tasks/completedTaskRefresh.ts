export interface CompletedTaskRefreshOptions {
  refresh: () => Promise<unknown>;
  markHandled: () => void;
  scheduleRetry: () => void;
  onError: (error: unknown) => void;
}

export interface CompletedTaskRefreshStorage {
  getItem: (key: string) => string | null;
  setItem: (key: string, value: string) => void;
}

export interface CompletedTaskRefreshCandidate {
  taskId: string;
  projectId?: string;
  status: string;
  updatedAt: number;
  completedAt?: number;
}

export interface CompletedTaskRefreshRegistration<
  TTask extends CompletedTaskRefreshCandidate,
> {
  marker: CompletedTaskRefreshMarker;
  selectSignature: (
    tasks: Record<string, TTask>,
    projectId?: string | null,
  ) => string;
}

export interface CompletedTaskRefreshMarker {
  hasBeenHandled: (taskId: string) => boolean;
  markHandled: (taskId: string) => void;
}

interface SelectCompletedTaskRefreshSignatureOptions<
  TTask extends CompletedTaskRefreshCandidate,
> {
  tasks: Record<string, TTask>;
  projectId?: string | null;
  marker: CompletedTaskRefreshMarker;
  matchesTask: (task: TTask) => boolean;
  signatureParts?: (task: TTask) => string[];
}

export interface CompletedTaskRefreshTimerApi {
  setTimeout: (callback: () => void, delayMs: number) => number;
  clearTimeout: (timerId: number) => void;
}

export function createCompletedTaskRefreshMarker(
  keyPrefix: string,
  getStorage: () => CompletedTaskRefreshStorage = () => sessionStorage,
) {
  const storageKey = (taskId: string) => `${keyPrefix}${taskId}`;

  return {
    hasBeenHandled(taskId: string): boolean {
      try {
        return getStorage().getItem(storageKey(taskId)) === '1';
      } catch {
        return false;
      }
    },
    markHandled(taskId: string): void {
      try {
        getStorage().setItem(storageKey(taskId), '1');
      } catch {
        // Refresh completion remains valid when session storage is unavailable.
      }
    },
  };
}

export function createCompletedTaskRefreshRegistration<
  TTask extends CompletedTaskRefreshCandidate,
>(
  keyPrefix: string,
  matchesTask: (task: TTask) => boolean,
  signatureParts?: (task: TTask) => string[],
  getStorage?: () => CompletedTaskRefreshStorage,
): CompletedTaskRefreshRegistration<TTask> {
  const marker = createCompletedTaskRefreshMarker(keyPrefix, getStorage);

  return {
    marker,
    selectSignature: (tasks, projectId) => selectLatestCompletedTaskRefreshSignature({
      tasks,
      projectId,
      marker,
      matchesTask,
      signatureParts,
    }),
  };
}

export function createCompletedTaskRefreshLock() {
  const inFlightTaskIds = new Set<string>();

  return {
    acquire(taskId: string): boolean {
      if (!taskId || inFlightTaskIds.has(taskId)) {
        return false;
      }
      inFlightTaskIds.add(taskId);
      return true;
    },
    release(taskId: string): void {
      if (taskId) {
        inFlightTaskIds.delete(taskId);
      }
    },
  };
}

export function selectLatestCompletedTaskRefreshSignature<
  TTask extends CompletedTaskRefreshCandidate,
>({
  tasks,
  projectId,
  marker,
  matchesTask,
  signatureParts = () => [],
}: SelectCompletedTaskRefreshSignatureOptions<TTask>): string {
  if (!projectId) {
    return '';
  }

  let latestTask: TTask | undefined;
  let latestTimestamp = -1;

  Object.values(tasks).forEach((task) => {
    if (
      task.projectId !== projectId
      || task.status !== 'completed'
      || !matchesTask(task)
      || marker.hasBeenHandled(task.taskId)
    ) {
      return;
    }

    const timestamp = task.completedAt ?? task.updatedAt;
    if (timestamp > latestTimestamp) {
      latestTask = task;
      latestTimestamp = timestamp;
    }
  });

  return latestTask
    ? [latestTask.taskId, ...signatureParts(latestTask), latestTimestamp].join(':')
    : '';
}

export function createCompletedTaskRefreshRetryScheduler(
  delayMs: number,
  onRetry: () => void,
  timerApi: CompletedTaskRefreshTimerApi = {
    setTimeout: (callback, delay) => window.setTimeout(callback, delay),
    clearTimeout: (timerId) => window.clearTimeout(timerId),
  },
) {
  let timerId: number | null = null;

  const cancel = () => {
    if (timerId === null) {
      return;
    }
    timerApi.clearTimeout(timerId);
    timerId = null;
  };

  return {
    schedule: () => {
      cancel();
      timerId = timerApi.setTimeout(() => {
        timerId = null;
        onRetry();
      }, delayMs);
    },
    cancel,
  };
}

export async function runCompletedTaskRefresh({
  refresh,
  markHandled,
  scheduleRetry,
  onError,
}: CompletedTaskRefreshOptions): Promise<boolean> {
  try {
    await refresh();
    markHandled();
    return true;
  } catch (error) {
    onError(error);
    scheduleRetry();
    return false;
  }
}
