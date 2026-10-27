import { syncBackgroundTaskUpdateToStore } from '../background-tasks/storeSync';
import type {
  BackgroundTaskRuntimeStatus,
  BackgroundTaskUpsertInput,
} from '../../types';
import type { NovelAutopilotBackgroundTaskSummary } from './types';

const BACKGROUND_TASK_STATUSES: readonly BackgroundTaskRuntimeStatus[] = [
  'pending',
  'running',
  'completed',
  'failed',
  'cancelled',
];

const normalizeBackgroundTaskStatus = (
  status?: string | null,
): BackgroundTaskRuntimeStatus | undefined => (
  BACKGROUND_TASK_STATUSES.includes(status as BackgroundTaskRuntimeStatus)
    ? status as BackgroundTaskRuntimeStatus
    : undefined
);

export const isNovelAutopilotDataTaskType = (taskType?: string | null) => (
  taskType === 'novel_book_autopilot'
);

export const toNovelAutopilotBackgroundTaskUpdate = (
  projectId: string,
  task?: NovelAutopilotBackgroundTaskSummary | null,
): BackgroundTaskUpsertInput | null => {
  const taskId = task?.task_id?.trim();
  const targetProjectId = projectId.trim();
  if (!task || !taskId || !targetProjectId) {
    return null;
  }

  const taskType = task.task_type?.trim() || 'novel_book_autopilot';
  if (!isNovelAutopilotDataTaskType(taskType)) {
    return null;
  }

  return {
    task_id: taskId,
    task_type: taskType,
    project_id: targetProjectId,
    status: normalizeBackgroundTaskStatus(task.status),
    progress: typeof task.progress === 'number' ? task.progress : undefined,
    message: task.message ?? undefined,
    execution_mode: 'auto',
    workflow_scope: 'novel_book_autopilot',
  };
};

export const syncNovelAutopilotBackgroundTaskSummary = (
  projectId: string,
  task?: NovelAutopilotBackgroundTaskSummary | null,
) => {
  const update = toNovelAutopilotBackgroundTaskUpdate(projectId, task);
  if (update) {
    syncBackgroundTaskUpdateToStore(update);
  }
  return update;
};
