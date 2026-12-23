import {
  cancelChapterTask,
  getChapterTaskStatus,
  resumeChapterTask,
  type ChapterGenerationOptions,
} from './chapterTaskOperations';
import { api, getAxiosErrorStatus, silentRequestConfig, type RequestConfigWithToastControl } from '../core/httpClient';
import type {
  ChapterActiveTasksResponse,
  ChapterBatchActiveResponse,
  ChapterBatchGenerateResponse,
} from './chapterTaskTypes';

type ChapterBatchGeneratePayload = ChapterGenerationOptions & {
  start_chapter_number: number;
  count: number;
  enable_analysis: boolean;
  style_id: number;
  target_word_count: number;
};

let chapterActiveTasksEndpointSupported = true;

export const isChapterActiveTasksEndpointSupported = () => chapterActiveTasksEndpointSupported;

export const chapterBatchTaskApi = {
  createBatchGenerateTask: async (
    projectId: string,
    payload: ChapterBatchGeneratePayload,
  ) => {
    return api.post<unknown, ChapterBatchGenerateResponse>(
      `/chapters/project/${projectId}/batch-generate`,
      payload,
    );
  },

  getBatchGenerateStatus: getChapterTaskStatus,

  getActiveBatchGenerateTask: async (projectId: string) => {
    const active = await api.get<unknown, ChapterBatchActiveResponse>(
      `/chapters/project/${projectId}/batch-generate/active`,
    );
    return active;
  },

  listActiveTasks: async (limit = 20) => {
    if (!chapterActiveTasksEndpointSupported) {
      return { total: 0, items: [] };
    }

    let response: ChapterActiveTasksResponse;
    try {
      response = await api.get<unknown, ChapterActiveTasksResponse>(
        '/chapters/batch-generate/active-tasks',
        { ...silentRequestConfig({ params: { limit } }), suppressAuthRedirect: true } as RequestConfigWithToastControl,
      );
    } catch (error: unknown) {
      if (getAxiosErrorStatus(error) === 404) {
        chapterActiveTasksEndpointSupported = false;
        return { total: 0, items: [] };
      }
      throw error;
    }

    return response;
  },

  cancelBatchGenerateTask: cancelChapterTask,
  resumeBatchGenerateTask: resumeChapterTask,
};
