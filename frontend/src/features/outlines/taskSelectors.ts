import type { TrackedBackgroundTask } from '../../store/backgroundTasks';
import { selectLatestActiveBackgroundTask } from '../../store/backgroundTaskSelectors';
import { createCompletedTaskRefreshRegistration } from '../background-tasks/completedTaskRefresh';
import {
  createCompletedTaskReplayStorage,
  OUTLINE_TASK_REPLAY_HANDLED_KEY_PREFIX,
  OUTLINE_TASK_REPLAY_REQUEST_KEY_PREFIX,
  selectCompletedTaskReplaySignature,
} from '../background-tasks/taskReplay';

// 仅投影任务状态，不在 selector 中发请求或修改持久化数据。
const OUTLINE_GENERATE_REFRESH_KEY_PREFIX = 'background-task-refresh:outline-generate:';
export const OUTLINE_GENERATE_REFRESH_RETRY_DELAY_MS = 2000;
export const outlineGenerateRefreshRegistration = createCompletedTaskRefreshRegistration<TrackedBackgroundTask>(
  OUTLINE_GENERATE_REFRESH_KEY_PREFIX,
  (task) => task.taskType === 'outline_generate',
);
export const outlineTaskReplayStorage = createCompletedTaskReplayStorage({
  handledKeyPrefix: OUTLINE_TASK_REPLAY_HANDLED_KEY_PREFIX,
  requestedTaskKeyPrefix: OUTLINE_TASK_REPLAY_REQUEST_KEY_PREFIX,
});

export const selectActiveOutlineGenerateTask = (
  tasks: Record<string, import('../../store/backgroundTasks').TrackedBackgroundTask>,
  projectId?: string | null,
) => selectLatestActiveBackgroundTask(
  tasks,
  projectId,
  (task) => task.taskType === 'outline_generate',
);

export const selectActiveOutlineExpandTask = (
  tasks: Record<string, import('../../store/backgroundTasks').TrackedBackgroundTask>,
  projectId?: string | null,
) => selectLatestActiveBackgroundTask(
  tasks,
  projectId,
  (task) => task.taskType === 'outline_expand' || task.taskType === 'outline_batch_expand',
);

export const selectHasActiveOutlineGenerateTask = (
  tasks: Record<string, import('../../store/backgroundTasks').TrackedBackgroundTask>,
  projectId?: string | null,
): boolean => Boolean(selectActiveOutlineGenerateTask(tasks, projectId));

export const selectHasActiveOutlineExpandTask = (
  tasks: Record<string, import('../../store/backgroundTasks').TrackedBackgroundTask>,
  projectId?: string | null,
): boolean => Boolean(selectActiveOutlineExpandTask(tasks, projectId));

export const selectOutlineReplayTaskSignature = (
  tasks: Record<string, import('../../store/backgroundTasks').TrackedBackgroundTask>,
  projectId?: string | null,
): string => selectCompletedTaskReplaySignature({
  tasks,
  projectId,
  storage: outlineTaskReplayStorage,
  matchesTask: (task) => task.taskType === 'outline_expand'
    || task.taskType === 'outline_batch_expand',
  signatureParts: (task) => [task.taskType],
});

export const selectOutlineGenerateRefreshTaskSignature = (
  tasks: Record<string, TrackedBackgroundTask>,
  projectId?: string | null,
): string => outlineGenerateRefreshRegistration.selectSignature(tasks, projectId);
