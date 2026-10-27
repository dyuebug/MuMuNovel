export interface TaskReplayStorageApi {
  getItem: (key: string) => string | null;
  setItem: (key: string, value: string) => void;
  removeItem: (key: string) => void;
}

export const WORLD_TASK_REPLAY_HANDLED_KEY_PREFIX = 'background-task-replay:world:';
export const WORLD_TASK_REPLAY_REQUEST_KEY_PREFIX = 'background-task-open:world:';
export const OUTLINE_TASK_REPLAY_HANDLED_KEY_PREFIX = 'background-task-replay:outline:';
export const OUTLINE_TASK_REPLAY_REQUEST_KEY_PREFIX = 'background-task-open:outline:';

const replayRequestKeyPrefixByTaskType: Record<string, string> = {
  world_regenerate: WORLD_TASK_REPLAY_REQUEST_KEY_PREFIX,
  outline_expand: OUTLINE_TASK_REPLAY_REQUEST_KEY_PREFIX,
  outline_batch_expand: OUTLINE_TASK_REPLAY_REQUEST_KEY_PREFIX,
};

interface TaskReplayCandidate {
  taskId: string;
  taskType: string;
  projectId?: string;
  status: string;
  result?: unknown;
  updatedAt: number;
  completedAt?: number;
}

interface TaskReplayRequestCandidate {
  taskId: string;
  taskType: string;
  projectId?: string;
  status: string;
  result?: unknown;
}

export interface CompletedTaskReplayStorage {
  hasBeenHandled: (taskId: string) => boolean;
  markHandled: (taskId: string) => void;
  getRequestedTaskId: (projectId: string) => string | null;
  clearRequestedTaskId: (projectId: string) => void;
}

interface CreateCompletedTaskReplayStorageOptions {
  handledKeyPrefix: string;
  requestedTaskKeyPrefix: string;
  getStorage?: () => TaskReplayStorageApi;
}

interface SelectCompletedTaskReplaySignatureOptions<TTask extends TaskReplayCandidate> {
  tasks: Record<string, TTask>;
  projectId?: string | null;
  storage: CompletedTaskReplayStorage;
  matchesTask: (task: TTask) => boolean;
  signatureParts?: (task: TTask) => string[];
}

export const createCompletedTaskReplayStorage = ({
  handledKeyPrefix,
  requestedTaskKeyPrefix,
  getStorage = () => sessionStorage,
}: CreateCompletedTaskReplayStorageOptions): CompletedTaskReplayStorage => ({
  hasBeenHandled(taskId) {
    try {
      return getStorage().getItem(`${handledKeyPrefix}${taskId}`) === '1';
    } catch {
      return false;
    }
  },
  markHandled(taskId) {
    try {
      getStorage().setItem(`${handledKeyPrefix}${taskId}`, '1');
    } catch {
      // Result replay remains usable when session storage is unavailable.
    }
  },
  getRequestedTaskId(projectId) {
    try {
      return getStorage().getItem(`${requestedTaskKeyPrefix}${projectId}`);
    } catch {
      return null;
    }
  },
  clearRequestedTaskId(projectId) {
    try {
      getStorage().removeItem(`${requestedTaskKeyPrefix}${projectId}`);
    } catch {
      // The requested result can still be shown when cleanup is unavailable.
    }
  },
});

export const requestCompletedTaskReplay = (
  task: TaskReplayRequestCandidate,
  getStorage: () => TaskReplayStorageApi = () => sessionStorage,
): boolean => {
  const requestedTaskKeyPrefix = replayRequestKeyPrefixByTaskType[task.taskType];
  if (
    !requestedTaskKeyPrefix
    || !task.projectId
    || task.status !== 'completed'
    || !task.result
  ) {
    return false;
  }

  try {
    getStorage().setItem(`${requestedTaskKeyPrefix}${task.projectId}`, task.taskId);
    return true;
  } catch {
    return false;
  }
};

export function selectCompletedTaskReplaySignature<TTask extends TaskReplayCandidate>({
  tasks,
  projectId,
  storage,
  matchesTask,
  signatureParts = () => [],
}: SelectCompletedTaskReplaySignatureOptions<TTask>): string {
  if (!projectId) {
    return '';
  }

  const requestedTaskId = storage.getRequestedTaskId(projectId);
  const completedTasks = Object.values(tasks).filter(
    (task) => task.projectId === projectId
      && matchesTask(task)
      && task.status === 'completed'
      && Boolean(task.result),
  );
  const completedTask = requestedTaskId
    ? completedTasks.find((task) => task.taskId === requestedTaskId)
    : completedTasks
      .filter((task) => !storage.hasBeenHandled(task.taskId))
      .sort(
        (left, right) => (right.completedAt ?? right.updatedAt)
          - (left.completedAt ?? left.updatedAt),
      )[0];

  if (!completedTask) {
    return '';
  }

  const replayMode = requestedTaskId ? 'requested' : 'latest';
  const timestamp = completedTask.completedAt ?? completedTask.updatedAt;
  return [completedTask.taskId, replayMode, ...signatureParts(completedTask), timestamp].join(':');
}
