import type {
  BackgroundTaskListResponse,
  BackgroundTaskStatus,
  ConfirmedAutopilotWorkflowTransitionRequest,
} from '../../services/modules/backgroundTaskTypes';
import type { BackgroundTaskStreamOptions } from '../../services/modules/backgroundTasks';
import { shouldTrackResponse, type TrackedResponseGuard } from './trackedResponseGuard';

type CreateBackgroundTaskRequest = {
  task_type: BackgroundTaskStatus['task_type'];
  project_id?: string;
  payload?: Record<string, unknown>;
  stage_code?: string;
  execution_mode?: 'interactive' | 'auto';
  workflow_scope?: string;
  checkpoint?: Record<string, unknown>;
};

type BackgroundTaskListParams = {
  project_id?: string;
  statuses?: string;
  active_only?: boolean;
  limit?: number;
};

type BackgroundTaskWorkflowUpdate = {
  stage_code?: string;
  execution_mode?: 'interactive' | 'auto';
  workflow_scope?: string;
  checkpoint?: Record<string, unknown>;
  message?: string;
  progress?: number;
};

export interface BackgroundTaskTransport {
  subscribeTaskStream: (taskId: string, options: BackgroundTaskStreamOptions) => () => void;
  createTask: (data: CreateBackgroundTaskRequest) => Promise<BackgroundTaskStatus>;
  createConfirmedAutopilotWorkflowTransition: (
    projectId: string,
    data: ConfirmedAutopilotWorkflowTransitionRequest,
  ) => Promise<BackgroundTaskStatus>;
  getTaskStatus: (taskId: string) => Promise<BackgroundTaskStatus>;
  listTasks: (params?: BackgroundTaskListParams) => Promise<BackgroundTaskListResponse>;
  updateWorkflowState: (
    taskId: string,
    payload: BackgroundTaskWorkflowUpdate,
  ) => Promise<BackgroundTaskStatus>;
  cancelTask: (taskId: string) => Promise<BackgroundTaskStatus>;
}

export interface BackgroundTaskTrackingOperations {
  removeTask: (taskId: string) => void;
  syncList: (response: BackgroundTaskListResponse) => BackgroundTaskListResponse;
  syncTask: (status: BackgroundTaskStatus) => BackgroundTaskStatus;
}

const syncStatus = (
  status: BackgroundTaskStatus,
  tracking: BackgroundTaskTrackingOperations,
  guard?: TrackedResponseGuard,
) => {
  if (!shouldTrackResponse(guard)) {
    return status;
  }
  if (status.error === 'task_missing') {
    tracking.removeTask(status.task_id);
    return status;
  }
  return tracking.syncTask(status);
};

export const createTrackedBackgroundTaskApi = (
  transport: BackgroundTaskTransport,
  tracking: BackgroundTaskTrackingOperations,
) => ({
  ...transport,

  createTask: async (...args: Parameters<BackgroundTaskTransport['createTask']>) => (
    tracking.syncTask(await transport.createTask(...args))
  ),

  createConfirmedAutopilotWorkflowTransition: async (
    ...args: Parameters<BackgroundTaskTransport['createConfirmedAutopilotWorkflowTransition']>
  ) => tracking.syncTask(
    await transport.createConfirmedAutopilotWorkflowTransition(...args),
  ),

  getTaskStatus: async (taskId: string, guard?: TrackedResponseGuard) => (
    syncStatus(await transport.getTaskStatus(taskId), tracking, guard)
  ),

  listTasks: async (...args: Parameters<BackgroundTaskTransport['listTasks']>) => (
    tracking.syncList(await transport.listTasks(...args))
  ),

  updateWorkflowState: async (...args: Parameters<BackgroundTaskTransport['updateWorkflowState']>) => (
    tracking.syncTask(await transport.updateWorkflowState(...args))
  ),

  cancelTask: async (...args: Parameters<BackgroundTaskTransport['cancelTask']>) => (
    syncStatus(await transport.cancelTask(...args), tracking)
  ),
});
