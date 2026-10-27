import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { message } from 'antd';
import type { NavigateFunction } from 'react-router-dom';
import { useShallow } from 'zustand/react/shallow';
import { noAuthRedirectConfig } from '../../../services/core/httpClient';
import { trackedBackgroundTaskApi as backgroundTaskApi } from '../trackedClient';
import { trackedChapterApi as chapterApi } from '../../chapters/trackedClient';
import { trackedChapterBatchTaskApi as chapterBatchTaskApi } from '../../chapters/batch-generation/trackedClient';
import { trackedChapterSingleTaskApi as chapterSingleTaskApi } from '../../chapters/workflows/trackedSingleTaskClient';
import {
  consumePendingBackgroundTaskCenterOpen,
  OPEN_BACKGROUND_TASK_CENTER_EVENT,
} from '../../../constants/backgroundTaskEvents';
import { useStore } from '../../../store';
import { useBackgroundTaskStore, type TrackedBackgroundTask } from '../../../store/backgroundTasks';
import { isTaskResumable } from '../../../components/backgroundTaskPresentation';
import {
  selectActiveBackgroundTaskPollKeys,
  selectActiveBackgroundTasks,
  selectBackgroundTaskSections,
  selectClosedBackgroundTaskSummarySnapshot,
  selectVisibleBackgroundTaskCount,
  selectVisibleBackgroundTasks,
  type TaskFilter,
} from '../model/selectors';
import { buildBackgroundTaskCenterSummary } from '../model/summary';
import { useRecoverableTaskSync } from './useRecoverableTaskSync';
import { useTaskNotifications } from './useTaskNotifications';
import { startBackgroundTaskCenterPolling } from '../backgroundTaskCenterPollingRuntime';

const statusPriority: Record<TrackedBackgroundTask['status'], number> = {
  running: 0,
  pending: 1,
  failed: 2,
  cancelled: 3,
  completed: 4,
};

const getErrorResponseStatus = (error: unknown): number | null => {
  if (typeof error !== 'object' || error === null || !('response' in error)) {
    return null;
  }

  const response = (error as { response?: unknown }).response;
  if (typeof response !== 'object' || response === null || !('status' in response)) {
    return null;
  }

  const status = (response as { status?: unknown }).status;
  return typeof status === 'number' ? status : null;
};

export type BackgroundTaskCenterController = {
  hiddenByRoute: boolean;
  focusProjectId: string | null;
  open: boolean;
  setOpen: (next: boolean) => void;
  isMobile: boolean;
  visibleTaskCount: number;
  activeTaskCount: number;
  tasks: TrackedBackgroundTask[];
  activeTasks: TrackedBackgroundTask[];
  taskFilter: TaskFilter;
  setTaskFilter: (next: TaskFilter) => void;
  filterOptions: Array<{ label: string; value: TaskFilter }>;
  taskSections: ReturnType<typeof selectBackgroundTaskSections>;
  summary: ReturnType<typeof buildBackgroundTaskCenterSummary>;
  clearTerminalTasks: () => void;
  resumeAllRecoverableTasks: () => Promise<void>;
  removeTask: (taskId: string) => void;
  cancelTask: (task: TrackedBackgroundTask) => Promise<void>;
  resumeTask: (task: TrackedBackgroundTask) => Promise<void>;
  canCancelTask: (task: TrackedBackgroundTask) => boolean;
  canResumeTask: (task: TrackedBackgroundTask) => boolean;
  cancellingTaskIds: Record<string, boolean>;
  resumingTaskIds: Record<string, boolean>;
  onNavigate: NavigateFunction;
};

export const useBackgroundTaskCenterController = (params: {
  pathname: string;
  navigate: NavigateFunction;
  isMobile: boolean;
}): BackgroundTaskCenterController => {
  const { pathname, navigate, isMobile } = params;

  const [open, setOpen] = useState(false);
  const [taskFilter, setTaskFilter] = useState<TaskFilter>('overview');
  const [cancellingTaskIds, setCancellingTaskIds] = useState<Record<string, boolean>>({});
  const [resumingTaskIds, setResumingTaskIds] = useState<Record<string, boolean>>({});

  const currentProjectId = useStore((state) => state.currentProject?.id ?? null);
  const knownProjectIdList = useStore(
    useShallow((state) => state.projects.map((project) => project.id)),
  );
  const hiddenByRoute = pathname === '/login' || pathname.startsWith('/auth/callback');
  const knownProjectIds = useMemo(() => new Set(knownProjectIdList), [knownProjectIdList]);
  const routeProjectId = useMemo(() => {
    const matched = pathname.match(/^\/project\/([^/]+)/);
    return matched?.[1] ?? null;
  }, [pathname]);
  const rawFocusProjectId = routeProjectId ?? currentProjectId;
  const focusProjectId =
    rawFocusProjectId && (knownProjectIds.size === 0 || knownProjectIds.has(rawFocusProjectId))
      ? rawFocusProjectId
      : null;

  const openedTasksMap = useBackgroundTaskStore(
    useShallow(
      useCallback(
        (state) => (open ? state.tasks : {}),
        [open],
      ),
    ),
  );
  const closedSummarySnapshot = useBackgroundTaskStore(
    useShallow(
      useCallback(
        (state) => (
          open
            ? {
                visibleTaskCount: 0,
                activeTaskCount: 0,
                currentProjectActiveCount: 0,
                failedTaskCount: 0,
                terminalTaskCount: 0,
                recoverableTaskCount: 0,
                otherActiveCount: 0,
              }
            : selectClosedBackgroundTaskSummarySnapshot(state.tasks, knownProjectIds, focusProjectId, isTaskResumable)
        ),
        [focusProjectId, knownProjectIds, open],
      ),
    ),
  );
  const closedActiveTaskPollKeys = useBackgroundTaskStore(
    useShallow(
      useCallback(
        (state) => (open ? [] : selectActiveBackgroundTaskPollKeys(state.tasks, knownProjectIds)),
        [knownProjectIds, open],
      ),
    ),
  );
  const claimedTaskPollingIds = useBackgroundTaskStore(
    useShallow((state) => Object.keys(state.taskPollingOwners)),
  );
  const claimedTaskPollingIdSet = useMemo(
    () => new Set(claimedTaskPollingIds),
    [claimedTaskPollingIds],
  );
  const removeTask = useBackgroundTaskStore((state) => state.removeTask);
  const clearTerminalTasks = useBackgroundTaskStore((state) => state.clearTerminalTasks);

  const visibleTaskCount = open
    ? selectVisibleBackgroundTaskCount(openedTasksMap, knownProjectIds)
    : closedSummarySnapshot.visibleTaskCount;

  const tasks = useMemo(
    () => (
      open
        ? selectVisibleBackgroundTasks(openedTasksMap, knownProjectIds, statusPriority)
        : []
    ),
    [open, openedTasksMap, knownProjectIds],
  );

  const activeTasks = useMemo(
    () => {
      if (open) {
        return selectActiveBackgroundTasks(tasks);
      }
      return [];
    },
    [open, tasks],
  );
  const activeTaskCount = open
    ? activeTasks.length
    : closedSummarySnapshot.activeTaskCount;
  const pollingActiveTasks = useMemo(
    () => (
      open
        ? activeTasks.filter((task) => !claimedTaskPollingIdSet.has(task.taskId))
        : closedActiveTaskPollKeys
          .filter((entry) => !claimedTaskPollingIdSet.has(entry.split('|')[1] || ''))
          .map((entry) => {
          const [taskType, taskId, projectId = '', chapterId = ''] = entry.split('|');
          return {
            taskId,
            taskType,
            projectId: projectId || undefined,
            checkpoint: chapterId ? { chapter_id: chapterId } : null,
          } as Pick<TrackedBackgroundTask, 'taskId' | 'taskType' | 'projectId' | 'checkpoint'>;
          })
    ),
    [activeTasks, claimedTaskPollingIdSet, closedActiveTaskPollKeys, open],
  );
  const activeTaskPollKey = useMemo(
    () => JSON.stringify(
      pollingActiveTasks
        .map((task) => [
          task.taskType,
          task.taskId,
          task.projectId ?? '',
          typeof task.checkpoint?.chapter_id === 'string' ? task.checkpoint.chapter_id : '',
        ])
        .sort((left, right) => JSON.stringify(left).localeCompare(JSON.stringify(right))),
    ),
    [pollingActiveTasks],
  );
  const pollingActiveTasksRef = useRef(pollingActiveTasks);
  useEffect(() => {
    pollingActiveTasksRef.current = pollingActiveTasks;
  }, [pollingActiveTasks]);

  const filterOptions = useMemo(
    () => [
      { label: '总览', value: 'overview' as const },
      { label: '进行中', value: 'active' as const },
      { label: '失败', value: 'failed' as const },
      ...(focusProjectId ? [{ label: '当前项目', value: 'current' as const }] : []),
    ],
    [focusProjectId],
  );

  useEffect(() => {
    if (!focusProjectId && taskFilter === 'current') {
      setTaskFilter('overview');
    }
  }, [focusProjectId, taskFilter]);

  const taskSections = useMemo(
    () => (open ? selectBackgroundTaskSections(tasks, focusProjectId, taskFilter) : []),
    [open, tasks, focusProjectId, taskFilter],
  );

  const summary = useMemo(
    () => (
      open
        ? buildBackgroundTaskCenterSummary({
            tasks,
            activeTasks,
            focusProjectId,
            isTaskResumable,
          })
        : {
            currentProjectActiveCount: closedSummarySnapshot.currentProjectActiveCount,
            terminalTaskCount: closedSummarySnapshot.terminalTaskCount,
            failedTaskCount: closedSummarySnapshot.failedTaskCount,
            recoverableTaskCount: closedSummarySnapshot.recoverableTaskCount,
            otherActiveCount: closedSummarySnapshot.otherActiveCount,
          }
    ),
    [activeTasks, closedSummarySnapshot, focusProjectId, open, tasks],
  );

  useEffect(() => {
    const handleOpenTaskCenter = () => {
      consumePendingBackgroundTaskCenterOpen();
      setOpen(true);
    };
    window.addEventListener(OPEN_BACKGROUND_TASK_CENTER_EVENT, handleOpenTaskCenter);

    if (consumePendingBackgroundTaskCenterOpen()) {
      setOpen(true);
    }

    return () => {
      window.removeEventListener(OPEN_BACKGROUND_TASK_CENTER_EVENT, handleOpenTaskCenter);
    };
  }, []);

  useRecoverableTaskSync({
    hiddenByRoute,
    open,
    activeTasksCount: open ? activeTasks.length : closedSummarySnapshot.activeTaskCount,
  });

  useEffect(() => {
    if (hiddenByRoute) return;
    if (activeTaskPollKey === '[]') return;

    const handleMissingTask = (
      taskId: string,
      error: unknown,
      isOwnerActive: () => boolean,
    ) => {
      if (!isOwnerActive()) return;
      if (getErrorResponseStatus(error) !== 404) return;
      removeTask(taskId);
    };

    const poll = async (isOwnerActive: () => boolean) => {
      const tasks = pollingActiveTasksRef.current;
      await Promise.allSettled(
        tasks.map((task) => {
          if (task.taskType === 'chapters_batch_generate') {
            return chapterBatchTaskApi
              .getBatchGenerateStatus(task.taskId, task.projectId, isOwnerActive)
              .catch((error: unknown) => handleMissingTask(task.taskId, error, isOwnerActive));
          }
          if (task.taskType === 'chapter_single_generate') {
            return chapterSingleTaskApi
              .getSingleGenerateTaskStatus(task.taskId, task.projectId, isOwnerActive)
              .catch((error: unknown) => handleMissingTask(task.taskId, error, isOwnerActive));
          }
          if (task.taskType === 'chapter_analysis') {
            const chapterId = typeof task.checkpoint?.chapter_id === 'string'
              ? task.checkpoint.chapter_id
              : undefined;
            if (!chapterId) return Promise.resolve(null);
            return chapterApi
              .getChapterAnalysisStatus(
                chapterId,
                task.projectId,
                noAuthRedirectConfig(),
                isOwnerActive,
              )
              .catch((error: unknown) => handleMissingTask(task.taskId, error, isOwnerActive));
          }
          return backgroundTaskApi
            .getTaskStatus(task.taskId, isOwnerActive)
            .catch((error: unknown) => handleMissingTask(task.taskId, error, isOwnerActive));
        }),
      );
    };

    return startBackgroundTaskCenterPolling(poll);
  }, [activeTaskPollKey, hiddenByRoute, removeTask]);

  useTaskNotifications({
    knownProjectIds,
    onNavigate: (to) => navigate(to),
  });

  const canResumeTask = (task: TrackedBackgroundTask) => isTaskResumable(task);

  const canCancelTask = (task: TrackedBackgroundTask) =>
    task.taskType !== 'chapter_analysis';

  const cancelTask = async (task: TrackedBackgroundTask) => {
    const taskId = task.taskId;
    if (cancellingTaskIds[taskId]) return;

    setCancellingTaskIds((prev) => ({ ...prev, [taskId]: true }));
    try {
      if (task.taskType === 'chapters_batch_generate') {
        await chapterBatchTaskApi.cancelBatchGenerateTask(taskId, task.projectId);
      } else if (task.taskType === 'chapter_single_generate') {
        await chapterSingleTaskApi.cancelSingleGenerateTask(taskId, task.projectId);
      } else {
        await backgroundTaskApi.cancelTask(taskId);
      }
      message.info('正在取消后台任务...');
    } catch (error) {
      const err = error as Error;
      message.error(err.message || '取消后台任务失败');
    } finally {
      setCancellingTaskIds((prev) => {
        const next = { ...prev };
        delete next[taskId];
        return next;
      });
    }
  };

  const resumeTask = async (task: TrackedBackgroundTask) => {
    const taskId = task.taskId;
    if (resumingTaskIds[taskId]) return;
    if (!canResumeTask(task)) return;

    setResumingTaskIds((prev) => ({ ...prev, [taskId]: true }));
    try {
      if (task.taskType === 'chapters_batch_generate') {
        await chapterBatchTaskApi.resumeBatchGenerateTask(taskId, task.projectId);
      } else {
        await chapterSingleTaskApi.resumeSingleGenerateTask(taskId, task.projectId);
      }
      message.success('已创建继续任务，正在排队执行');
    } catch (error) {
      const err = error as Error;
      message.error(err.message || '继续任务失败');
    } finally {
      setResumingTaskIds((prev) => {
        const next = { ...prev };
        delete next[taskId];
        return next;
      });
    }
  };

  const resumeAllRecoverableTasks = async () => {
    const recoverableTasks = tasks.filter(canResumeTask).filter((task) => !resumingTaskIds[task.taskId]);
    if (recoverableTasks.length === 0) {
      message.info('暂无可继续的失败任务');
      return;
    }

    setResumingTaskIds((prev) => {
      const next = { ...prev };
      recoverableTasks.forEach((task) => {
        next[task.taskId] = true;
      });
      return next;
    });

    const results = await Promise.allSettled(
      recoverableTasks.map((task) =>
        task.taskType === 'chapters_batch_generate'
          ? chapterBatchTaskApi.resumeBatchGenerateTask(task.taskId, task.projectId)
          : chapterSingleTaskApi.resumeSingleGenerateTask(task.taskId, task.projectId),
      ),
    );

    const successCount = results.filter((result) => result.status === 'fulfilled').length;
    const failedCount = results.length - successCount;

    setResumingTaskIds((prev) => {
      const next = { ...prev };
      recoverableTasks.forEach((task) => {
        delete next[task.taskId];
      });
      return next;
    });

    if (successCount > 0) {
      message.success(`已重新排队 ${successCount} 个任务`);
    }
    if (failedCount > 0) {
      message.warning(`${failedCount} 个任务继续失败，请逐个检查`);
    }
  };

  return {
    hiddenByRoute,
    focusProjectId,
    open,
    setOpen,
    isMobile,
    visibleTaskCount,
    activeTaskCount,
    tasks,
    activeTasks,
    taskFilter,
    setTaskFilter,
    filterOptions,
    taskSections,
    summary,
    clearTerminalTasks,
    resumeAllRecoverableTasks,
    removeTask,
    cancelTask,
    resumeTask,
    canCancelTask,
    canResumeTask,
    cancellingTaskIds,
    resumingTaskIds,
    onNavigate: navigate,
  };
};
