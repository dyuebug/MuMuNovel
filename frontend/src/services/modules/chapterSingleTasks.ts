import type {
  CreativeMode,
  PlotStage,
  QualityPreset,
  StoryFocus,
} from '../../types';
import { api, silentRequestConfig, type RequestConfigWithToastControl } from '../core/httpClient';
import type {
  ChapterBatchCancelResponse,
  ChapterBatchGenerateStatusResponse,
  ChapterBatchResumeResponse,
  ChapterSingleGenerateResponse,
} from './chapterTaskTypes';

export type ChapterSingleGeneratePayload = {
  style_id?: number;
  target_word_count?: number;
  model?: string;
  narrative_perspective?: string;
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

export const chapterSingleTaskApi = {
  createSingleGenerateTask: async (
    chapterId: string,
    payload: ChapterSingleGeneratePayload,
  ) => {
    const created = await api.post<unknown, ChapterSingleGenerateResponse>(
      `/chapters/${chapterId}/generate-background`,
      payload,
    );
    return created;
  },

  getSingleGenerateTaskStatus: async (taskId: string) => {
    const status = await api.get<unknown, ChapterBatchGenerateStatusResponse>(
      `/chapters/batch-generate/${taskId}/status`,
      { ...silentRequestConfig(), suppressAuthRedirect: true } as RequestConfigWithToastControl,
    );
    return status;
  },

  cancelSingleGenerateTask: async (taskId: string) => {
    const cancelled = await api.post<unknown, ChapterBatchCancelResponse>(
      `/chapters/batch-generate/${taskId}/cancel`,
    );
    return cancelled;
  },

  resumeSingleGenerateTask: async (taskId: string) => {
    const resumed = await api.post<unknown, ChapterBatchResumeResponse>(
      `/chapters/batch-generate/${taskId}/resume`,
    );
    return resumed;
  },
};
