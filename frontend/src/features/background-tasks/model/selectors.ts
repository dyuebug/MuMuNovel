import { isActiveBackgroundTask, type TrackedBackgroundTask } from '../../../store/backgroundTaskModel';
import {
  groupBackgroundTasksByCategory,
  selectActiveBackgroundTasks,
  selectBackgroundTaskList,
  selectBackgroundTaskSections,
  selectCurrentProjectActiveTaskCount,
  selectFailedBackgroundTaskCount,
  selectRecoverableBackgroundTaskCount,
  selectTerminalBackgroundTaskCount,
  selectVisibleBackgroundTasks,
  type BackgroundTaskSection,
  type BackgroundTaskStatusPriority,
  type TaskFilter,
} from '../../../store/backgroundTaskSelectors';

export {
  groupBackgroundTasksByCategory,
  selectActiveBackgroundTasks,
  selectBackgroundTaskList,
  selectBackgroundTaskSections,
  selectCurrentProjectActiveTaskCount,
  selectFailedBackgroundTaskCount,
  selectRecoverableBackgroundTaskCount,
  selectTerminalBackgroundTaskCount,
  selectVisibleBackgroundTasks,
  type BackgroundTaskSection,
  type BackgroundTaskStatusPriority,
  type TaskFilter,
};

const filterVisibleBackgroundTasks = (
  tasks: TrackedBackgroundTask[],
  knownProjectIds: Set<string>,
): TrackedBackgroundTask[] => (
  knownProjectIds.size > 0
    ? tasks.filter((task) => !task.projectId || knownProjectIds.has(task.projectId))
    : tasks
);

export const selectVisibleBackgroundTaskCount = (
  tasksMap: Record<string, TrackedBackgroundTask>,
  knownProjectIds: Set<string>,
): number => filterVisibleBackgroundTasks(selectBackgroundTaskList(tasksMap), knownProjectIds).length;

export const selectClosedBackgroundTaskSummarySnapshot = (
  tasksMap: Record<string, TrackedBackgroundTask>,
  knownProjectIds: Set<string>,
  focusProjectId: string | null,
  isTaskResumable: (task: TrackedBackgroundTask) => boolean,
) => {
  const visibleTasks = filterVisibleBackgroundTasks(selectBackgroundTaskList(tasksMap), knownProjectIds);
  let activeTaskCount = 0;
  let currentProjectActiveCount = 0;
  let failedTaskCount = 0;
  let terminalTaskCount = 0;
  let recoverableTaskCount = 0;

  visibleTasks.forEach((task) => {
    const active = isActiveBackgroundTask(task);

    if (active) {
      activeTaskCount += 1;
      if (!focusProjectId || task.projectId === focusProjectId) {
        currentProjectActiveCount += 1;
      }
    }

    if (task.status === 'failed') {
      failedTaskCount += 1;
    }

    if (task.status === 'completed' || task.status === 'failed' || task.status === 'cancelled') {
      terminalTaskCount += 1;
    }

    if (isTaskResumable(task)) {
      recoverableTaskCount += 1;
    }
  });

  return {
    visibleTaskCount: visibleTasks.length,
    activeTaskCount,
    currentProjectActiveCount,
    failedTaskCount,
    terminalTaskCount,
    recoverableTaskCount,
    otherActiveCount: Math.max(0, activeTaskCount - currentProjectActiveCount),
  };
};

export const selectActiveBackgroundTaskPollKeys = (
  tasksMap: Record<string, TrackedBackgroundTask>,
  knownProjectIds: Set<string>,
): string[] => filterVisibleBackgroundTasks(selectBackgroundTaskList(tasksMap), knownProjectIds)
  .filter(isActiveBackgroundTask)
  .map((task) => {
    const chapterId = typeof task.checkpoint?.chapter_id === 'string'
      ? task.checkpoint.chapter_id
      : '';
    return [task.taskType, task.taskId, task.projectId ?? '', chapterId].join('|');
  })
  .sort();

export const selectVisibleBackgroundTaskStatusSignatures = (
  tasksMap: Record<string, TrackedBackgroundTask>,
  knownProjectIds: Set<string>,
): string[] => filterVisibleBackgroundTasks(selectBackgroundTaskList(tasksMap), knownProjectIds)
  .map((task) => `${task.taskId}|${task.status}`)
  .sort();
