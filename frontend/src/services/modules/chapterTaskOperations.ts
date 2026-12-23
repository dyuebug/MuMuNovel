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
} from './chapterTaskTypes';

export type ChapterGenerationOptions = {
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

const taskPath = (id: string) => `/chapters/batch-generate/${id}`;

export const getChapterTaskStatus = (id: string) =>
  api.get<unknown, ChapterBatchGenerateStatusResponse>(
    `${taskPath(id)}/status`,
    { ...silentRequestConfig(), suppressAuthRedirect: true } as RequestConfigWithToastControl,
  );

export const cancelChapterTask = (id: string) =>
  api.post<unknown, ChapterBatchCancelResponse>(`${taskPath(id)}/cancel`);

export const resumeChapterTask = (id: string) =>
  api.post<unknown, ChapterBatchResumeResponse>(`${taskPath(id)}/resume`);
