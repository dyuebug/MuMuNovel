import { backgroundTaskApi } from '../../services/modules/backgroundTasks';
import {
  removeBackgroundTaskFromStore,
  syncBackgroundTaskListToStore,
  syncBackgroundTaskToStore,
} from './storeSync';
import { createTrackedBackgroundTaskApi } from './trackedClientFactory';

const defaultTrackingOperations = {
  removeTask: removeBackgroundTaskFromStore,
  syncList: syncBackgroundTaskListToStore,
  syncTask: syncBackgroundTaskToStore,
};

export const trackedBackgroundTaskApi = createTrackedBackgroundTaskApi(
  backgroundTaskApi,
  defaultTrackingOperations,
);

export type TrackedBackgroundTaskApi = typeof trackedBackgroundTaskApi;
