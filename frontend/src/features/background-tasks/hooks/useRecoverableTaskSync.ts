import { useEffect, useRef } from 'react';
import { trackedBackgroundTaskApi as backgroundTaskApi } from '../trackedClient';
import { trackedChapterBatchTaskApi as chapterBatchTaskApi } from '../../chapters/batch-generation/trackedClient';
import { useBackgroundTaskStore } from '../../../store/backgroundTasks';
import { isBackgroundTasksEndpointSupported } from '../../../services/modules/backgroundTasks';
import { isChapterActiveTasksEndpointSupported } from '../../../services/modules/chapterBatchTasks';
import { startSerialPolling } from '../../../utils/serialPolling';
import {
  applyRecoverableTaskSyncSnapshot,
  createRecoverableTaskSyncCoordinator,
} from '../recoverableTaskSyncCoordinator';

const RECOVERABLE_TASK_SYNC_INTERVAL_MS = 8000;

const recoverableTaskSyncCoordinator = createRecoverableTaskSyncCoordinator(async () => {
  const [background, chapterBatch] = await Promise.all([
    backgroundTaskApi.listTasks({ active_only: true, limit: 100 })
      .then((response) => ({
        activeTaskIds: (response.items ?? []).map((item) => item.task_id),
        authoritative: isBackgroundTasksEndpointSupported(),
      }))
      .catch(() => ({ activeTaskIds: [], authoritative: false })),
    chapterBatchTaskApi.listActiveTasks(100)
      .then((response) => ({
        activeTaskIds: (response.items ?? []).map((item) => item.batch_id),
        authoritative: !response.stale && isChapterActiveTasksEndpointSupported(),
      }))
      .catch(() => ({ activeTaskIds: [], authoritative: false })),
  ]);

  return { background, chapterBatch };
});

export const useRecoverableTaskSync = (params: {
  hiddenByRoute: boolean;
  open: boolean;
  activeTasksCount: number;
}) => {
  const { hiddenByRoute, open, activeTasksCount } = params;
  const recoverableTasksInitializedRef = useRef(false);

  useEffect(() => {
    if (hiddenByRoute) return;

    let stopped = false;
    const ownerId = Symbol('recoverable-task-sync-owner');

    const syncRecoverableTasks = (
      startIfIdle: boolean,
      isPollingOwnerActive: () => boolean = () => true,
    ) => {
      if (stopped) return Promise.resolve();
      return recoverableTaskSyncCoordinator.sync({
        ownerId,
        startIfIdle,
        isOwnerActive: () => !stopped && isPollingOwnerActive(),
        applySnapshot: (snapshot) => {
          applyRecoverableTaskSyncSnapshot(
            snapshot,
            (activeTaskIds, scope) => {
              useBackgroundTaskStore.getState().pruneMissingActiveTasks(activeTaskIds, scope);
            },
          );
        },
      });
    };

    const reportSyncError = (error: unknown) => {
      if (!stopped) {
        console.error('Failed to synchronize recoverable tasks.', error);
      }
    };

    const requestOneTimeSync = (startIfIdle: boolean) => {
      void syncRecoverableTasks(startIfIdle).catch(reportSyncError);
    };

    let initialSyncTimer: number | null = null;
    const shouldStartSync = !recoverableTasksInitializedRef.current || open;

    if (!open) {
      if (shouldStartSync && activeTasksCount === 0) {
        initialSyncTimer = window.setTimeout(() => {
          if (!stopped) {
            recoverableTasksInitializedRef.current = true;
            requestOneTimeSync(true);
          }
        }, 2500);
      } else if (shouldStartSync) {
        recoverableTasksInitializedRef.current = true;
        requestOneTimeSync(true);
      } else {
        requestOneTimeSync(false);
      }
      return () => {
        stopped = true;
        if (initialSyncTimer !== null) {
          window.clearTimeout(initialSyncTimer);
        }
      };
    }

    recoverableTasksInitializedRef.current = true;
    const stopPolling = startSerialPolling(
      (isPollingOwnerActive) => syncRecoverableTasks(true, isPollingOwnerActive),
      {
        intervalMs: RECOVERABLE_TASK_SYNC_INTERVAL_MS,
        onError: reportSyncError,
      },
    );

    return () => {
      stopped = true;
      stopPolling();
    };
  }, [activeTasksCount, hiddenByRoute, open]);
};
