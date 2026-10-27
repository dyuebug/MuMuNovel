import type {
  CreativeMode,
  PlotStage,
  QualityPreset,
  StoryFocus,
} from '../../types';
import { api, getAxiosErrorStatus, silentRequestConfig, type RequestConfigWithToastControl } from '../core/httpClient';
import type {
  ChapterActiveTasksResponse,
  ChapterBatchActiveResponse,
  ChapterBatchCancelResponse,
  ChapterBatchGenerateResponse,
  ChapterBatchGenerateStatusResponse,
  ChapterBatchResumeResponse,
} from './chapterTaskTypes';

type ChapterBatchGeneratePayload = {
  start_chapter_number: number;
  count: number;
  enable_analysis: boolean;
  style_id: number;
  target_word_count: number;
  model?: string;
  creative_mode?: CreativeMode;
  story_focus?: StoryFocus;
  plot_stage?: PlotStage;
  story_creation_brief?: string;
  quality_preset?: QualityPreset;
  quality_notes?: string;
  enable_web_research?: boolean;
  web_research_query?: string;
  story_repair_summary?: string;
  story_repair_targets?: string[];
  story_preserve_strengths?: string[];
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

  getBatchGenerateStatus: async (batchId: string) => {
    const status = await api.get<unknown, ChapterBatchGenerateStatusResponse>(
      `/chapters/batch-generate/${batchId}/status`,
      { ...silentRequestConfig(), suppressAuthRedirect: true } as RequestConfigWithToastControl,
    );
    return status;
  },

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

  cancelBatchGenerateTask: async (batchId: string) => {
    const cancelled = await api.post<unknown, ChapterBatchCancelResponse>(
      `/chapters/batch-generate/${batchId}/cancel`,
    );
    return cancelled;
  },

  resumeBatchGenerateTask: async (batchId: string) => {
    const resumed = await api.post<unknown, ChapterBatchResumeResponse>(
      `/chapters/batch-generate/${batchId}/resume`,
    );
    return resumed;
  },
};
