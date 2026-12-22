import { useBackgroundTaskStore } from '../../store/backgroundTasks';
import { useStore } from '../../store';
import { captureTaskReadGuard } from './trackedResponseGuard';
import type { AnalysisTask } from '../../types';
import type {
  BackgroundTaskListResponse,
  BackgroundTaskStatus,
  BackgroundTaskUpdate,
} from '../../services/modules/backgroundTaskTypes';
import type { ChapterActiveTasksResponse } from '../../services/modules/chapterTaskTypes';
import {
  buildChapterAnalysisTaskStoreUpdate,
  buildChapterTaskStoreUpdate,
  type ChapterTaskStoreUpdateInput,
} from './model/chapterTaskProjection';

export interface BackgroundTaskStoreSyncPort {
  getKnownProjectIds: () => Set<string>;
  upsertTask: (task: BackgroundTaskUpdate) => void;
  removeTask: (taskId: string) => void;
  pruneTasksByProjectIds: (projectIds: string[]) => void;
}

const defaultPort: BackgroundTaskStoreSyncPort = {
  getKnownProjectIds: () => new Set(useStore.getState().projects.map((project) => project.id)),
  upsertTask: (task) => useBackgroundTaskStore.getState().upsertTask(task),
  removeTask: (taskId) => useBackgroundTaskStore.getState().removeTask(taskId),
  pruneTasksByProjectIds: (projectIds) => (
    useBackgroundTaskStore.getState().pruneTasksByProjectIds(projectIds)
  ),
};

const syncProjectScopedTaskItems = <T extends { project_id?: string | null }>(
  items: T[] | null | undefined,
  port: BackgroundTaskStoreSyncPort,
  syncItem: (item: T) => void,
): T[] => {
  const projectIds = port.getKnownProjectIds();
  const sourceItems = items ?? [];
  const filteredItems = projectIds.size > 0
    ? sourceItems.filter((item) => !item.project_id || projectIds.has(item.project_id))
    : sourceItems;

  if (projectIds.size > 0) {
    port.pruneTasksByProjectIds([...projectIds]);
  }
  filteredItems.forEach(syncItem);
  return filteredItems;
};

export const buildMissingBackgroundTaskStatus = (taskId: string): BackgroundTaskStatus => {
  const now = new Date().toISOString();
  return {
    task_id: taskId,
    task_type: 'unknown',
    project_id: '',
    status: 'cancelled',
    progress: 100,
    message: '任务不存在',
    result: null,
    error: 'task_missing',
    created_at: now,
    updated_at: now,
    completed_at: now,
  };
};

export const syncBackgroundTaskToStore = (
  task: BackgroundTaskStatus,
  port: BackgroundTaskStoreSyncPort = defaultPort,
) => {
  port.upsertTask(task);
  return task;
};

export const syncBackgroundTaskUpdateToStore = (
  task: BackgroundTaskUpdate,
  port: BackgroundTaskStoreSyncPort = defaultPort,
) => {
  port.upsertTask(task);
  return task;
};

export const captureChapterTaskReadGuard = () => captureTaskReadGuard(
  () => useBackgroundTaskStore.getState().tasks,
);

export const syncChapterTaskToStore = (
  input: ChapterTaskStoreUpdateInput,
  port: BackgroundTaskStoreSyncPort = defaultPort,
): BackgroundTaskUpdate => syncBackgroundTaskUpdateToStore(
  buildChapterTaskStoreUpdate(input),
  port,
);

export const syncChapterAnalysisTaskToStore = (
  task: AnalysisTask,
  projectId?: string,
  messageOverride?: string,
  port: BackgroundTaskStoreSyncPort = defaultPort,
): BackgroundTaskUpdate | null => {
  const update = buildChapterAnalysisTaskStoreUpdate(task, projectId, messageOverride);
  return update ? syncBackgroundTaskUpdateToStore(update, port) : null;
};

export const removeBackgroundTaskFromStore = (
  taskId: string,
  port: BackgroundTaskStoreSyncPort = defaultPort,
) => {
  port.removeTask(taskId);
};

export const syncBackgroundTaskListToStore = (
  data: BackgroundTaskListResponse,
  port: BackgroundTaskStoreSyncPort = defaultPort,
): BackgroundTaskListResponse => {
  const items = syncProjectScopedTaskItems(data.items, port, (item) => port.upsertTask(item));
  return { ...data, items };
};

export const syncChapterActiveTaskListToStore = (
  data: ChapterActiveTasksResponse,
  port: BackgroundTaskStoreSyncPort = defaultPort,
): ChapterActiveTasksResponse => {
  const items = syncProjectScopedTaskItems(data.items, port, (task) => {
    syncChapterTaskToStore({
      taskType: task.task_type,
      taskId: task.batch_id,
      status: task.status,
      total: task.total,
      completed: task.completed,
      projectId: task.project_id,
      currentChapterNumber: task.current_chapter_number ?? null,
      errorMessage: task.error_message ?? null,
      stageCode: task.stage_code ?? '6.writing',
      executionMode: task.execution_mode ?? 'interactive',
      checkpoint: task.checkpoint ?? undefined,
      activeStoryRepairPayload: task.active_story_repair_payload ?? undefined,
      createdAt: task.created_at,
      completedAt: task.completed_at,
    }, port);
  });
  return { ...data, items };
};
