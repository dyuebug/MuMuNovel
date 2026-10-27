import type { ChapterSingleGeneratePayload } from '../../../services/modules/chapterSingleTasks';
import type {
  ChapterBatchGenerateStatusResponse,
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
  getTaskStatus: (
    taskId: string,
    projectId?: string,
  ) => Promise<ChapterBatchGenerateStatusResponse>;
  getChapter: (chapterId: string) => Promise<{ content?: string | null }>;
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
  getChapterContent: async (chapterId) => {
    const chapter = await dependencies.getChapter(chapterId);
    return typeof chapter.content === 'string' ? chapter.content : '';
  },
  getCandidateDraftContent: async (chapterId) => {
    const response = await dependencies.getCandidateDraft(chapterId);
    return response?.candidate_draft ?? null;
  },
  fetchStream: dependencies.fetchStream,
  wait: dependencies.wait,
  getTrackedCancellationMessage: dependencies.getTrackedCancellationMessage,
  scheduleRefresh: dependencies.scheduleRefresh,
});
