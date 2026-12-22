import { useCallback } from 'react';
import { useStore } from '../../../store';
import { syncProjectToStoreById } from '../../projects/storeSync';
import { refreshSingleChapterGenerationData } from './generationDataRefresh';
import { startDefaultChapterGenerationWorkflow } from './generationRuntimeAdapter';
import type {
  CreativeMode,
  PlotStage,
  QualityPreset,
  StoryFocus,
} from '../../../types';

export function useChapterGenerationWorkflow({
  refreshChapters,
}: {
  refreshChapters: (projectId?: string) => Promise<unknown>;
}) {
  const currentProjectId = useStore((state) => state.currentProject?.id);
  const refreshGenerationData = useCallback(async () => {
    await refreshSingleChapterGenerationData(currentProjectId, {
      refreshChapters,
      refreshProject: (projectId) => syncProjectToStoreById(
        projectId,
        { preserveDifferentCurrentProject: true },
      ),
    });
  }, [currentProjectId, refreshChapters]);

  const generateChapterContentStream = useCallback(async (
    chapterId: string,
    onProgress?: (content: string) => void,
    styleId?: number,
    targetWordCount?: number,
    onProgressUpdate?: (message: string, progress: number) => void,
    model?: string,
    narrativePerspective?: string,
    creativeMode?: CreativeMode,
    storyFocus?: StoryFocus,
    plotStage?: PlotStage,
    storyCreationBrief?: string,
    qualityPreset?: QualityPreset,
    qualityNotes?: string,
    storyRepairSummary?: string,
    storyRepairTargets?: string[],
    storyPreserveStrengths?: string[],
    onChunk?: (content: string) => void,
    onReasoningChunk?: (content: string) => void,
    isSessionActive?: () => boolean,
  ) => {
    return startDefaultChapterGenerationWorkflow({
      chapterId,
      projectId: currentProjectId,
      refreshGenerationData,
      isSessionActive,
      onProgress,
      onChunk,
      onReasoningChunk,
      styleId,
      targetWordCount,
      onProgressUpdate,
      model,
      narrativePerspective,
      creativeMode,
      storyFocus,
      plotStage,
      storyCreationBrief,
      qualityPreset,
      qualityNotes,
      storyRepairSummary,
      storyRepairTargets,
      storyPreserveStrengths,
    });
  }, [currentProjectId, refreshGenerationData]);

  return {
    generateChapterContentStream,
  };
}
