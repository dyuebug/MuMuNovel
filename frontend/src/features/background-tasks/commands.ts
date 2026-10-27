import { useBackgroundTaskStore } from '../../store/backgroundTasks';

export interface BackgroundTaskPollingOwnershipOperations {
  claimTaskPolling: (taskId: string, ownerId: string) => void;
  releaseTaskPolling: (taskId: string, ownerId: string) => void;
}

export const createBackgroundTaskPollingCommands = (
  operations: BackgroundTaskPollingOwnershipOperations,
) => ({
  claimBackgroundTaskPolling: (taskId: string, ownerId: string): void => {
    operations.claimTaskPolling(taskId, ownerId);
  },
  releaseBackgroundTaskPolling: (taskId: string, ownerId: string): void => {
    operations.releaseTaskPolling(taskId, ownerId);
  },
});

export const {
  claimBackgroundTaskPolling,
  releaseBackgroundTaskPolling,
} = createBackgroundTaskPollingCommands({
  claimTaskPolling: (taskId, ownerId) => {
    useBackgroundTaskStore.getState().claimTaskPolling(taskId, ownerId);
  },
  releaseTaskPolling: (taskId, ownerId) => {
    useBackgroundTaskStore.getState().releaseTaskPolling(taskId, ownerId);
  },
});
