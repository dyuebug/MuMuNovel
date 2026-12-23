import type { ChapterSingleGeneratePayload } from '../../../services/modules/chapterSingleTasks';
import type {
  ChapterSingleGenerateResponse,
} from '../../../services/modules/chapterTaskTypes';
import type { ChapterCandidateDraft } from '../../../types';
import type { ChapterGenerationRuntimePort } from './generationRuntime';

export interface ChapterGenerationRuntimeDependencies {
  createTask: (
    chapterId: string,
    payload: ChapterSingleGeneratePayload,
    projectId?: string,
  ) => Promise<ChapterSingleGenerateResponse>;
  getTaskStatus: ChapterGenerationRuntimePort['getTaskStatus'];
  getChapter: ChapterGenerationRuntimePort['getChapter'];
  getCandidateDraft: (chapterId: string) => Promise<{
    candidate_draft?: Pick<ChapterCandidateDraft, 'content' | 'content_preview'> | null;
  }>;
  fetchStream: ChapterGenerationRuntimePort['fetchStream'];
  wait: ChapterGenerationRuntimePort['wait'];
  getTrackedCancellationMessage: ChapterGenerationRuntimePort['getTrackedCancellationMessage'];
  scheduleRefresh: ChapterGenerationRuntimePort['scheduleRefresh'];
}

export const createChapterGenerationRuntimePort = (
  dependencies: ChapterGenerationRuntimeDependencies,
): ChapterGenerationRuntimePort => ({
  createTask: dependencies.createTask,
  getTaskStatus: dependencies.getTaskStatus,
  getChapter: dependencies.getChapter,
  getCandidateDraftContent: async (chapterId) => {
    const response = await dependencies.getCandidateDraft(chapterId);
    return response?.candidate_draft ?? null;
  },
  fetchStream: dependencies.fetchStream,
  wait: dependencies.wait,
  getTrackedCancellationMessage: dependencies.getTrackedCancellationMessage,
  scheduleRefresh: dependencies.scheduleRefresh,
});
