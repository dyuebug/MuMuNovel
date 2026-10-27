import {
  api,
  buildApiUrl,
  getAxiosErrorStatus,
  silentRequestConfig,
  type RequestConfigWithToastControl,
} from '../core/httpClient';
import { SSEClient, type SSEClientOptions } from '../../utils/sseClient';
import type {
  BackgroundTaskListResponse,
  BackgroundTaskStatus,
  ConfirmedAutopilotWorkflowTransitionRequest,
} from './backgroundTaskTypes';

export type {
  BackgroundTaskListResponse,
  BackgroundTaskStatus,
  ConfirmedAutopilotWorkflowTransitionRequest,
} from './backgroundTaskTypes';

let backgroundTasksEndpointSupported = true;

export const isBackgroundTasksEndpointSupported = () => backgroundTasksEndpointSupported;

const buildMissingBackgroundTaskStatus = (taskId: string): BackgroundTaskStatus => {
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

export type BackgroundTaskStreamOptions = Pick<
  SSEClientOptions,
  'onChunk' | 'onReasoningChunk'
>;

export const backgroundTaskApi = {
  subscribeTaskStream: (
    taskId: string,
    options: BackgroundTaskStreamOptions,
  ): (() => void) => {
    const client = new SSEClient(
      buildApiUrl(`/background-tasks/${encodeURIComponent(taskId)}/stream`),
      options,
    );

    void client.connect().catch(() => {
      // 实时输出是 best-effort；断线时仍由状态轮询负责终态与正式结果。
    });

    return () => client.close();
  },

  createTask: async (data: {
    task_type: BackgroundTaskStatus['task_type'];
    project_id?: string;
    payload?: Record<string, unknown>;
    stage_code?: string;
    execution_mode?: 'interactive' | 'auto';
    workflow_scope?: string;
    checkpoint?: Record<string, unknown>;
  }) => {
    return api.post<unknown, BackgroundTaskStatus>('/background-tasks', data);
  },

  createConfirmedAutopilotWorkflowTransition: async (
    projectId: string,
    data: ConfirmedAutopilotWorkflowTransitionRequest,
  ) => {
    return api.post<unknown, BackgroundTaskStatus>(
      `/projects/${projectId}/autopilot/actions`,
      data,
    );
  },

  getTaskStatus: async (taskId: string) => {
    try {
      const status = await api.get<unknown, BackgroundTaskStatus>(
        `/background-tasks/${taskId}`,
        { ...silentRequestConfig(), suppressAuthRedirect: true } as RequestConfigWithToastControl,
      );
      return status;
    } catch (error: unknown) {
      if (getAxiosErrorStatus(error) === 404) {
        return buildMissingBackgroundTaskStatus(taskId);
      }
      throw error;
    }
  },

  listTasks: async (params?: {
    project_id?: string;
    statuses?: string;
    active_only?: boolean;
    limit?: number;
  }) => {
    if (!backgroundTasksEndpointSupported) {
      return { total: 0, items: [] } as BackgroundTaskListResponse;
    }

    let data: BackgroundTaskListResponse;
    try {
      data = await api.get<unknown, BackgroundTaskListResponse>(
        '/background-tasks',
        { ...silentRequestConfig({ params }), suppressAuthRedirect: true } as RequestConfigWithToastControl,
      );
    } catch (error: unknown) {
      if (getAxiosErrorStatus(error) === 404) {
        backgroundTasksEndpointSupported = false;
        return { total: 0, items: [] } as BackgroundTaskListResponse;
      }
      throw error;
    }

    return data;
  },

  updateWorkflowState: async (
    taskId: string,
    payload: {
      stage_code?: string;
      execution_mode?: 'interactive' | 'auto';
      workflow_scope?: string;
      checkpoint?: Record<string, unknown>;
      message?: string;
      progress?: number;
    },
  ) => {
    return api.patch<unknown, BackgroundTaskStatus>(`/background-tasks/${taskId}/workflow-state`, payload);
  },

  cancelTask: async (taskId: string) => {
    try {
      return await api.post<unknown, BackgroundTaskStatus>(`/background-tasks/${taskId}/cancel`);
    } catch (error: unknown) {
      if (getAxiosErrorStatus(error) === 404) {
        return buildMissingBackgroundTaskStatus(taskId);
      }
      throw error;
    }
  },
};
