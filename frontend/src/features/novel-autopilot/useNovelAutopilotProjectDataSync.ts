import { useCallback, useEffect, useMemo, useRef } from 'react';

import { useBackgroundTaskStore } from '../../store/backgroundTasks';
import { novelAutopilotApi } from '../../services/modules/novelAutopilot';
import { useCompletedTaskRefresh } from '../background-tasks/hooks/useCompletedTaskRefresh';
import { trackedBackgroundTaskApi } from '../background-tasks/trackedClient';
import { createAutopilotProjectDataRefreshOwner } from './projectDataRefresh';
import { buildAutopilotProjectDataRevision } from './projectDataRevision';
import { createAutopilotProjectDataSyncCoordinator } from './projectDataSyncCoordinator';
import {
  autopilotProjectDataRefreshMarker,
  selectCompletedNovelAutopilotDataTaskRefreshSignature,
} from './projectDataTaskRefresh';
import { loadLatestNovelAutopilotRunSnapshot } from './runSnapshot';

const AUTOPILOT_PROJECT_DATA_REFRESH_RETRY_DELAY_MS = 2_000;

export function useNovelAutopilotProjectDataSync(
  projectId?: string,
  enabled = true,
) {
  const mountedRef = useRef(true);
  const activeProjectIdRef = useRef(projectId);
  const syncErrorRef = useRef<unknown>(null);
  activeProjectIdRef.current = projectId;

  const isActive = useCallback(() => (
    mountedRef.current
    && enabled
    && Boolean(projectId)
    && activeProjectIdRef.current === projectId
  ), [enabled, projectId]);

  const refreshOwner = useMemo(() => ({
    projectId,
    coordinator: createAutopilotProjectDataRefreshOwner(),
  }), [projectId]);
  const refreshProjectData = refreshOwner.coordinator.refresh;
  const projectDataSync = useMemo(() => createAutopilotProjectDataSyncCoordinator(
    projectId ?? '',
    {
      buildRevision: buildAutopilotProjectDataRevision,
      refresh: refreshProjectData,
      isActive,
      onSynchronized: () => {
        syncErrorRef.current = null;
      },
      onError: (error) => {
        syncErrorRef.current = error;
      },
    },
  ), [isActive, projectId, refreshProjectData]);

  const completedTaskSignature = useBackgroundTaskStore(
    (state) => selectCompletedNovelAutopilotDataTaskRefreshSignature(
      state.tasks,
      projectId,
    ),
  );

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (!enabled) {
      projectDataSync.reset();
      refreshOwner.coordinator.dispose();
      return;
    }
    refreshOwner.coordinator.activate();
    return () => {
      projectDataSync.reset();
      refreshOwner.coordinator.dispose();
    };
  }, [enabled, projectDataSync, refreshOwner]);

  const synchronizeLatest = useCallback(async () => {
    if (!projectId || !isActive()) {
      return;
    }

    const snapshot = await loadLatestNovelAutopilotRunSnapshot(
      novelAutopilotApi,
      projectId,
    );
    if (!isActive()) {
      return;
    }

    const activeTaskId = snapshot.run?.active_background_task_id;
    syncErrorRef.current = null;
    await Promise.all([
      projectDataSync.synchronize(snapshot.steps, snapshot.humanDecisions),
      activeTaskId
        ? trackedBackgroundTaskApi.getTaskStatus(activeTaskId, isActive)
        : Promise.resolve(),
    ]);
    if (syncErrorRef.current) {
      throw syncErrorRef.current;
    }
  }, [isActive, projectDataSync, projectId]);

  useEffect(() => {
    if (!enabled || !projectId) {
      return;
    }
    void synchronizeLatest().catch((error) => {
      if (isActive()) {
        console.error('Failed to initialize autopilot project data synchronization:', error);
      }
    });
  }, [enabled, isActive, projectId, synchronizeLatest]);

  useCompletedTaskRefresh({
    enabled: enabled && Boolean(projectId),
    marker: autopilotProjectDataRefreshMarker,
    signature: completedTaskSignature,
    retryDelayMs: AUTOPILOT_PROJECT_DATA_REFRESH_RETRY_DELAY_MS,
    refresh: synchronizeLatest,
    onError: (error) => {
      if (isActive()) {
        console.error('Failed to refresh project data after an autopilot task:', error);
      }
    },
  });
}
