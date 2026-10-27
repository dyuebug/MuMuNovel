import type { ActiveTaskScope } from '../../store/backgroundTaskModel';

export interface RecoverableTaskSourceSnapshot {
  activeTaskIds: string[];
  authoritative: boolean;
}

export interface RecoverableTaskSyncSnapshot {
  background: RecoverableTaskSourceSnapshot;
  chapterBatch: RecoverableTaskSourceSnapshot;
}

export interface RecoverableTaskPruneOperation {
  activeTaskIds: string[];
  scope?: ActiveTaskScope;
}

export interface RecoverableTaskSyncInvocation {
  applySnapshot: (snapshot: RecoverableTaskSyncSnapshot) => void;
  isOwnerActive: () => boolean;
  ownerId: symbol;
  startIfIdle: boolean;
}

export interface RecoverableTaskSyncCoordinator {
  sync: (invocation: RecoverableTaskSyncInvocation) => Promise<void>;
}

export const buildRecoverableTaskPruneOperations = (
  snapshot: RecoverableTaskSyncSnapshot,
): RecoverableTaskPruneOperation[] => {
  const { background, chapterBatch } = snapshot;

  if (background.authoritative && chapterBatch.authoritative) {
    return [{
      activeTaskIds: [...background.activeTaskIds, ...chapterBatch.activeTaskIds],
    }];
  }

  const operations: RecoverableTaskPruneOperation[] = [];
  if (background.authoritative) {
    operations.push({
      activeTaskIds: background.activeTaskIds,
      scope: 'background',
    });
  }
  if (chapterBatch.authoritative) {
    operations.push({
      activeTaskIds: chapterBatch.activeTaskIds,
      scope: 'chapter_batch',
    });
  }
  return operations;
};

export const applyRecoverableTaskSyncSnapshot = (
  snapshot: RecoverableTaskSyncSnapshot,
  pruneMissingActiveTasks: (
    activeTaskIds: string[],
    scope?: ActiveTaskScope,
  ) => void,
): void => {
  buildRecoverableTaskPruneOperations(snapshot).forEach(({ activeTaskIds, scope }) => {
    pruneMissingActiveTasks(activeTaskIds, scope);
  });
};

export const createRecoverableTaskSyncCoordinator = (
  loadSnapshot: () => Promise<RecoverableTaskSyncSnapshot>,
): RecoverableTaskSyncCoordinator => {
  let activeFlight: {
    appliedOwnerIds: Set<symbol>;
    promise: Promise<RecoverableTaskSyncSnapshot>;
  } | null = null;

  return {
    sync: async (invocation) => {
      if (!activeFlight) {
        if (!invocation.startIfIdle) {
          return;
        }

        const flight = {
          appliedOwnerIds: new Set<symbol>(),
          promise: loadSnapshot(),
        };
        activeFlight = flight;
        void flight.promise.finally(() => {
          if (activeFlight === flight) {
            activeFlight = null;
          }
        }).catch(() => {
          // The caller awaiting this flight owns error handling.
        });
      }

      const flight = activeFlight;
      const snapshot = await flight.promise;
      if (!invocation.isOwnerActive() || flight.appliedOwnerIds.has(invocation.ownerId)) {
        return;
      }

      flight.appliedOwnerIds.add(invocation.ownerId);
      invocation.applySnapshot(snapshot);
    },
  };
};
