import type { SSEClientOptions } from '../../utils/sseClient';
import { backgroundTaskApi, type BackgroundTaskStatus } from './backgroundTasks';
import { runBackgroundTaskWithPollingClient } from './wizardBackgroundPollingRunner';

export {
  createBackgroundTaskPollingRunner,
  type WizardBackgroundTaskClient,
} from './wizardBackgroundPollingRunner';

export const runBackgroundTaskWithPolling = async <T>(
  taskType: BackgroundTaskStatus['task_type'],
  projectId: string | undefined,
  payload: Record<string, unknown>,
  options?: SSEClientOptions<T>,
): Promise<T> => runBackgroundTaskWithPollingClient(
  taskType,
  projectId,
  payload,
  options,
  backgroundTaskApi,
);
