import {
  cancelChapterTask,
  getChapterTaskStatus,
  resumeChapterTask,
  type ChapterGenerationOptions,
} from './chapterTaskOperations';
import { api } from '../core/httpClient';
import type { ChapterSingleGenerateResponse } from './chapterTaskTypes';

export type ChapterSingleGeneratePayload = ChapterGenerationOptions & {
  style_id?: number;
  target_word_count?: number;
  narrative_perspective?: string;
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

  getSingleGenerateTaskStatus: getChapterTaskStatus,

  cancelSingleGenerateTask: cancelChapterTask,
  resumeSingleGenerateTask: resumeChapterTask,
};
