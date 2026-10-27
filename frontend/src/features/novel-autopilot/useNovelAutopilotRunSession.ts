import { useCallback, useEffect, useMemo, useRef } from 'react';

import { isRequestCancelledError } from '../../services/core/httpClient';
import { novelAutopilotApi } from '../../services/modules/novelAutopilot';
import { trackedBackgroundTaskApi } from '../background-tasks/trackedClient';
import { createLatestRequestFence } from './latestRequestFence';
import { startNovelAutopilotPolling } from './pollingRuntime';
import { createAutopilotProjectDataRefreshOwner } from './projectDataRefresh';
import { buildAutopilotProjectDataRevision } from './projectDataRevision';
import { createAutopilotProjectDataSyncCoordinator } from './projectDataSyncCoordinator';
import { executeNovelAutopilotRead } from './readCoordinator';
import type { NovelAutopilotWorkbenchAction } from './reducer';
import {
  loadLatestNovelAutopilotRunSnapshot,
  loadNovelAutopilotRunSnapshot,
} from './runSnapshot';
import { createTrailingRefreshScheduler } from './trailingRefreshScheduler';
import { isNovelAutopilotRunTerminal, type NovelAutopilotRun } from './types';

const ACTIVE_POLL_INTERVAL_MS = 2_000;
const TERMINAL_POLL_INTERVAL_MS = 10_000;

interface UseNovelAutopilotRunSessionOptions {
  projectId: string;
  run: NovelAutopilotRun | null;
  dispatch: (action: NovelAutopilotWorkbenchAction) => void;
}

export function useNovelAutopilotRunSession({
  projectId,
  run,
  dispatch,
}: UseNovelAutopilotRunSessionOptions) {
  const mountedRef = useRef(true);
  const requestFence = useMemo(() => createLatestRequestFence(), []);
  const activeProjectIdRef = useRef(projectId);
  const activeRunIdRef = useRef<string | null>(run?.id ?? null);
  activeProjectIdRef.current = projectId;
  activeRunIdRef.current = run?.id ?? null;
  const isActive = useCallback(() => (
    mountedRef.current && activeProjectIdRef.current === projectId
  ), [projectId]);
  const projectDataRefreshOwner = useMemo(
    () => ({
      projectId,
      coordinator: createAutopilotProjectDataRefreshOwner(),
    }),
    [projectId],
  );
  const refreshProjectData = projectDataRefreshOwner.coordinator.refresh;
  const projectDataSync = useMemo(() => createAutopilotProjectDataSyncCoordinator(
    projectId,
    {
      buildRevision: buildAutopilotProjectDataRevision,
      refresh: refreshProjectData,
      isActive,
      onSynchronized: () => {
        dispatch({ type: 'project_data_sync_succeeded' });
      },
      onError: (error) => {
        console.error('Failed to synchronize project data after autopilot update:', error);
        dispatch({
          type: 'project_data_sync_failed',
          error: '自动创作状态已更新，但章节、角色或大纲等共享数据暂未同步。系统将在下一轮状态同步时自动重试。',
        });
      },
    },
  ), [dispatch, isActive, projectId, refreshProjectData]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      requestFence.invalidate();
    };
  }, [requestFence]);

  useEffect(() => {
    projectDataRefreshOwner.coordinator.activate();
    return () => {
      projectDataRefreshOwner.coordinator.dispose();
    };
  }, [projectDataRefreshOwner]);

  const activeBackgroundTaskId = run?.active_background_task_id;
  useEffect(() => {
    if (!activeBackgroundTaskId) {
      return;
    }
    void trackedBackgroundTaskApi
      .getTaskStatus(activeBackgroundTaskId, isActive)
      .catch((error) => {
        if (isActive()) {
          console.error('Failed to track the active autopilot background task:', error);
        }
      });
  }, [activeBackgroundTaskId, isActive]);

  const load = useCallback(async () => {
    await executeNovelAutopilotRead({
      requestFence,
      isOwnerActive: isActive,
      operation: () => loadLatestNovelAutopilotRunSnapshot(
        novelAutopilotApi,
        projectId,
      ),
      fallbackErrorMessage: '加载自动创作运行状态失败',
      isCancelledError: isRequestCancelledError,
      onStarted: () => dispatch({ type: 'load_started' }),
      onSucceeded: ({ run: loadedRun, steps, humanDecisions }) => {
        dispatch({ type: 'load_succeeded', run: loadedRun, steps, humanDecisions });
      },
      afterSuccess: ({ steps, humanDecisions }) => (
        projectDataSync.synchronize(steps, humanDecisions)
      ),
      onFailed: (error) => dispatch({ type: 'load_failed', error }),
    });
  }, [dispatch, isActive, projectDataSync, projectId, requestFence]);

  const refreshOnce = useCallback(async (showRefreshing: boolean) => {
    const runId = activeRunIdRef.current;
    if (!runId || activeProjectIdRef.current !== projectId) {
      return;
    }
    await executeNovelAutopilotRead({
      requestFence,
      isOwnerActive: () => (
        mountedRef.current
        && activeProjectIdRef.current === projectId
        && activeRunIdRef.current === runId
      ),
      operation: () => loadNovelAutopilotRunSnapshot(
        novelAutopilotApi,
        projectId,
        runId,
      ),
      fallbackErrorMessage: '刷新自动创作状态失败',
      isCancelledError: isRequestCancelledError,
      onStarted: showRefreshing
        ? () => dispatch({ type: 'refresh_started' })
        : undefined,
      onSucceeded: ({ run: refreshedRun, steps, humanDecisions }) => {
        dispatch({
          type: 'refresh_succeeded',
          run: refreshedRun,
          steps,
          humanDecisions,
        });
      },
      afterSuccess: ({ steps, humanDecisions }) => (
        projectDataSync.synchronize(steps, humanDecisions)
      ),
      onFailed: (error) => dispatch({ type: 'refresh_failed', error }),
    });
  }, [dispatch, projectDataSync, projectId, requestFence]);

  const refreshScheduler = useMemo(() => createTrailingRefreshScheduler({
    runOnce: refreshOnce,
    isActive: () => (
      mountedRef.current
      && activeProjectIdRef.current === projectId
      && Boolean(activeRunIdRef.current)
    ),
  }), [projectId, refreshOnce]);
  const refresh = useCallback(
    (showRefreshing = true) => refreshScheduler.request(showRefreshing),
    [refreshScheduler],
  );

  useEffect(() => () => {
    refreshScheduler.reset();
  }, [refreshScheduler]);

  useEffect(() => {
    requestFence.invalidate();
    projectDataSync.reset();
    refreshScheduler.reset();
    dispatch({ type: 'reset' });
    void load();
  }, [dispatch, load, projectDataSync, refreshScheduler, requestFence]);

  const pollingRunId = run?.id;
  const pollingRunStatus = run?.status;
  useEffect(() => {
    if (!pollingRunId || !pollingRunStatus) {
      return;
    }
    const interval = isNovelAutopilotRunTerminal(pollingRunStatus)
      ? TERMINAL_POLL_INTERVAL_MS
      : ACTIVE_POLL_INTERVAL_MS;
    return startNovelAutopilotPolling(
      async (isOwnerActive) => {
        if (!isOwnerActive()) return;
        await refresh(false);
      },
      {
        intervalMs: interval,
        onError: (error) => {
          console.error('Failed to poll novel autopilot run:', error);
        },
      },
    );
  }, [pollingRunId, pollingRunStatus, refresh]);

  return {
    requestFence,
    isActive,
    load,
    refresh,
  };
}
