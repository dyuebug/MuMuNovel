import { message, type FormInstance } from 'antd';
import type { Dispatch, MutableRefObject, SetStateAction } from 'react';
import { trackPendingChapterAnalysisTask } from '../../../features/chapters/analysisTaskTracking';
import type {
  AnalysisTask,
  CreativeMode,
  PlotStage,
  QualityPreset,
  StoryFocus,
} from '../../../types';
import type {
  StoryBeatPlannerDraft,
  StoryCreationSnapshotReason,
  StorySceneOutlineDraft,
} from '../../../utils/storyCreationDraft';
import type {
  GenerateChapterContentStreamResult,
} from '../../../features/chapters/workflows/generationRuntime';
import { useChapterGenerationUiStore } from '../../../store/chapterGenerationUi';
import { getApiErrorMessage } from '../../../utils/httpError';

export type GenerateChapterContentStream = (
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
) => Promise<GenerateChapterContentStreamResult>;

export interface SingleStoryPresetStateLike {
  singleStoryCreationControlCard?: {
    promptBrief?: string | null;
  };
  singleStoryRepairPayload?: {
    storyRepairSummary?: string;
    storyRepairTargets?: string[];
    storyPreserveStrengths?: string[];
  };
}

export interface PreparedSingleChapterGenerationRequest {
  styleId?: number;
  targetWordCount?: number;
  model?: string;
  narrativePerspective?: string;
  creativeMode?: CreativeMode;
  storyFocus?: StoryFocus;
  plotStage?: PlotStage;
  storyCreationBrief?: string;
  qualityPreset?: QualityPreset;
  qualityNotes?: string;
  storyRepairSummary?: string;
  storyRepairTargets?: string[];
  storyPreserveStrengths?: string[];
}

export async function prepareSingleChapterGenerationRequest({
  loadSingleStoryPresetState,
  resolveStoryCreationPromptState,
  singleStoryCreationBriefDraft,
  projectDefaultStoryCreationBrief,
  singleStoryBeatPlannerDraft,
  singleStorySceneOutlineDraft,
  selectedStyleId,
  targetWordCount,
  selectedModel,
  temporaryNarrativePerspective,
  selectedCreativeMode,
  selectedStoryFocus,
  selectedPlotStage,
  selectedQualityPreset,
  selectedQualityNotes,
}: {
  loadSingleStoryPresetState: () => Promise<SingleStoryPresetStateLike>;
  resolveStoryCreationPromptState: (options: {
    scope: 'single';
    briefDraft?: string | null;
    defaultBrief?: string | null;
    beatPlannerDraft?: Partial<StoryBeatPlannerDraft> | null;
    sceneOutlineDraft?: Partial<StorySceneOutlineDraft> | null;
  }) => { prompt?: string };
  singleStoryCreationBriefDraft: string;
  projectDefaultStoryCreationBrief: string;
  singleStoryBeatPlannerDraft?: Partial<StoryBeatPlannerDraft> | null;
  singleStorySceneOutlineDraft?: Partial<StorySceneOutlineDraft> | null;
  selectedStyleId?: number;
  targetWordCount?: number;
  selectedModel?: string;
  temporaryNarrativePerspective?: string;
  selectedCreativeMode?: CreativeMode;
  selectedStoryFocus?: StoryFocus;
  selectedPlotStage?: PlotStage;
  selectedQualityPreset?: QualityPreset;
  selectedQualityNotes: string;
}): Promise<PreparedSingleChapterGenerationRequest> {
  const latestSingleStoryPresetState = await loadSingleStoryPresetState();
  const latestSingleSystemStoryCreationBrief = latestSingleStoryPresetState.singleStoryCreationControlCard?.promptBrief ?? '';
  const { prompt: latestResolvedSingleStoryCreationBrief } = resolveStoryCreationPromptState({
    scope: 'single',
    briefDraft: singleStoryCreationBriefDraft,
    defaultBrief: latestSingleSystemStoryCreationBrief || projectDefaultStoryCreationBrief,
    beatPlannerDraft: singleStoryBeatPlannerDraft,
    sceneOutlineDraft: singleStorySceneOutlineDraft,
  });

  return {
    styleId: selectedStyleId,
    targetWordCount,
    model: selectedModel,
    narrativePerspective: temporaryNarrativePerspective,
    creativeMode: selectedCreativeMode,
    storyFocus: selectedStoryFocus,
    plotStage: selectedPlotStage,
    storyCreationBrief: latestResolvedSingleStoryCreationBrief,
    qualityPreset: selectedQualityPreset,
    qualityNotes: selectedQualityNotes.trim() || undefined,
    storyRepairSummary: latestSingleStoryPresetState.singleStoryRepairPayload?.storyRepairSummary,
    storyRepairTargets: latestSingleStoryPresetState.singleStoryRepairPayload?.storyRepairTargets,
    storyPreserveStrengths: latestSingleStoryPresetState.singleStoryRepairPayload?.storyPreserveStrengths,
  };
}

export function trackSingleChapterGenerationResult({
  chapterId,
  progressMessageKey,
  result,
  currentProjectId,
  isPageActiveRef,
  editorForm,
  isEditorOpenRef,
  editingChapterIdRef,
  updateAnalysisTasksMap,
  startPollingTask,
  setRunningSingleChapterTasks,
  setChapterQualityRefreshToken,
  isGenerationRunActive,
}: {
  chapterId: string;
  progressMessageKey: string;
  result: GenerateChapterContentStreamResult;
  currentProjectId?: string;
  isPageActiveRef: MutableRefObject<boolean>;
  editorForm: FormInstance<{ content?: string }>;
  isEditorOpenRef: MutableRefObject<boolean>;
  editingChapterIdRef: MutableRefObject<string | null>;
  updateAnalysisTasksMap: (
    updater: Record<string, AnalysisTask> | ((prev: Record<string, AnalysisTask>) => Record<string, AnalysisTask>)
  ) => void;
  startPollingTask: (chapterId: string) => void;
  setRunningSingleChapterTasks: Dispatch<SetStateAction<Record<string, string>>>;
  setChapterQualityRefreshToken: Dispatch<SetStateAction<number>>;
  isGenerationRunActive?: () => boolean;
}) {
  const isCurrent = () => isPageActiveRef.current && (isGenerationRunActive?.() ?? true);
  if (result.generation_task_id && isCurrent()) {
    setRunningSingleChapterTasks((prev) => ({
      ...prev,
      [chapterId]: result.generation_task_id,
    }));
  }

  if (isCurrent()) message.open({
    key: progressMessageKey,
    type: 'loading',
    content: 'Generation task is still running in the background...',
    duration: 0,
  });

  result.completion
    .then(async (finalResult) => {
      if (!isCurrent()) {
        return;
      }

      if (isEditorOpenRef.current && editingChapterIdRef.current === chapterId) {
        const hasContentTouched = editorForm.isFieldsTouched(['content']);

        if (!hasContentTouched && finalResult?.content) {
          editorForm.setFieldsValue({ content: finalResult.content });
        } else if (hasContentTouched) {
          message.info('Generated content is ready, but the editor content was changed locally.');
        }
      }

      message.open({
        key: progressMessageKey,
        type: finalResult?.content_source === 'candidate_draft' ? 'info' : 'success',
        content: finalResult?.content_source === 'candidate_draft'
          ? 'Generation completed. Candidate draft is ready for review.'
          : 'Chapter content updated.',
        duration: finalResult?.content_source === 'candidate_draft' ? 3 : 2,
      });

      if (finalResult?.analysis_task_id) {
        const pendingTask = trackPendingChapterAnalysisTask({
          taskId: finalResult.analysis_task_id,
          chapterId,
          projectId: currentProjectId,
        });

        updateAnalysisTasksMap((prev) => ({
          ...prev,
          [chapterId]: pendingTask,
        }));

        if (isPageActiveRef.current) {
          startPollingTask(chapterId);
        }
      }

      if (isPageActiveRef.current && isEditorOpenRef.current && editingChapterIdRef.current === chapterId) {
        setChapterQualityRefreshToken((prev) => prev + 1);
      }
    })
    .catch((error) => {
      if (!isCurrent()) {
        return;
      }

      message.open({
        key: progressMessageKey,
        type: 'error',
        content: `Chapter generation failed: ${getApiErrorMessage(error, 'Unknown error')}`,
        duration: 4,
      });
    })
    .finally(() => {
      if (isCurrent()) {
        useChapterGenerationUiStore.getState().resetSingleOverlay();
      } else {
        message.destroy(progressMessageKey);
      }
      if (!isPageActiveRef.current) return;

      setRunningSingleChapterTasks((prev) => {
        if (prev[chapterId] !== result.generation_task_id) return prev;
        const next = { ...prev };
        delete next[chapterId];
        return next;
      });
    });
}

export async function startSingleChapterGenerationWorkflow({
  editingId,
  runningSingleChapterTasks,
  saveSingleStoryCreationSnapshot,
  setIsContinuing,
  loadSingleStoryPresetState,
  resolveStoryCreationPromptState,
  singleStoryCreationBriefDraft,
  projectDefaultStoryCreationBrief,
  singleStoryBeatPlannerDraft,
  singleStorySceneOutlineDraft,
  selectedStyleId,
  targetWordCount,
  selectedModel,
  temporaryNarrativePerspective,
  selectedCreativeMode,
  selectedStoryFocus,
  selectedPlotStage,
  selectedQualityPreset,
  selectedQualityNotes,
  generateChapterContentStream,
  currentProjectId,
  isPageActiveRef,
  editorForm,
  isEditorOpenRef,
  editingChapterIdRef,
  updateAnalysisTasksMap,
  startPollingTask,
  setRunningSingleChapterTasks,
  setChapterQualityRefreshToken,
  onModelChunk,
  onModelReasoningChunk,
  isGenerationRunActive,
}: {
  editingId: string | null;
  runningSingleChapterTasks: Record<string, string>;
  saveSingleStoryCreationSnapshot: (
    reason: StoryCreationSnapshotReason,
    options?: { silent?: boolean; label?: string },
  ) => Promise<unknown> | void;
  setIsContinuing: Dispatch<SetStateAction<boolean>>;
  loadSingleStoryPresetState: () => Promise<SingleStoryPresetStateLike>;
  resolveStoryCreationPromptState: (options: {
    scope: 'single';
    briefDraft?: string | null;
    defaultBrief?: string | null;
    beatPlannerDraft?: Partial<StoryBeatPlannerDraft> | null;
    sceneOutlineDraft?: Partial<StorySceneOutlineDraft> | null;
  }) => { prompt?: string };
  singleStoryCreationBriefDraft: string;
  projectDefaultStoryCreationBrief: string;
  singleStoryBeatPlannerDraft?: Partial<StoryBeatPlannerDraft> | null;
  singleStorySceneOutlineDraft?: Partial<StorySceneOutlineDraft> | null;
  selectedStyleId?: number;
  targetWordCount?: number;
  selectedModel?: string;
  temporaryNarrativePerspective?: string;
  selectedCreativeMode?: CreativeMode;
  selectedStoryFocus?: StoryFocus;
  selectedPlotStage?: PlotStage;
  selectedQualityPreset?: QualityPreset;
  selectedQualityNotes: string;
  generateChapterContentStream: GenerateChapterContentStream;
  currentProjectId?: string;
  isPageActiveRef: MutableRefObject<boolean>;
  editorForm: FormInstance<{ content?: string }>;
  isEditorOpenRef: MutableRefObject<boolean>;
  editingChapterIdRef: MutableRefObject<string | null>;
  updateAnalysisTasksMap: (
    updater: Record<string, AnalysisTask> | ((prev: Record<string, AnalysisTask>) => Record<string, AnalysisTask>)
  ) => void;
  startPollingTask: (chapterId: string) => void;
  setRunningSingleChapterTasks: Dispatch<SetStateAction<Record<string, string>>>;
  setChapterQualityRefreshToken: Dispatch<SetStateAction<number>>;
  onModelChunk?: (content: string) => void;
  onModelReasoningChunk?: (content: string) => void;
  isGenerationRunActive?: () => boolean;
}): Promise<void> {
  if (!editingId) {
    return;
  }

  const chapterId = editingId;

  if (runningSingleChapterTasks[chapterId]) {
    message.info('A generation task is already running for this chapter.');
    return;
  }

  let completionTracked = false;
  const shouldApplyGenerationUi = () => isGenerationRunActive?.() ?? true;

  try {
    void saveSingleStoryCreationSnapshot('generate', { silent: true });
    setIsContinuing(true);
    if (!shouldApplyGenerationUi()) {
      return;
    }
    useChapterGenerationUiStore.getState().setSingleOverlay({
      loading: true,
      progress: 0,
      message: 'Generating chapter...',
    });

    const generationRequest = await prepareSingleChapterGenerationRequest({
      loadSingleStoryPresetState,
      resolveStoryCreationPromptState,
      singleStoryCreationBriefDraft,
      projectDefaultStoryCreationBrief,
      singleStoryBeatPlannerDraft,
      singleStorySceneOutlineDraft,
      selectedStyleId,
      targetWordCount,
      selectedModel,
      temporaryNarrativePerspective,
      selectedCreativeMode,
      selectedStoryFocus,
      selectedPlotStage,
      selectedQualityPreset,
      selectedQualityNotes,
    });

    if (!shouldApplyGenerationUi()) return;
    const result = await generateChapterContentStream(
      chapterId,
      undefined,
      generationRequest.styleId,
      generationRequest.targetWordCount,
      (progressMsg, progressValue) => {
        if (!shouldApplyGenerationUi()) return;
        useChapterGenerationUiStore.getState().setSingleOverlay({
          progress: progressValue,
          message: progressMsg,
        });
      },
      generationRequest.model,
      generationRequest.narrativePerspective,
      generationRequest.creativeMode,
      generationRequest.storyFocus,
      generationRequest.plotStage,
      generationRequest.storyCreationBrief,
      generationRequest.qualityPreset,
      generationRequest.qualityNotes,
      generationRequest.storyRepairSummary,
      generationRequest.storyRepairTargets,
      generationRequest.storyPreserveStrengths,
      (content) => {
        if (shouldApplyGenerationUi()) onModelChunk?.(content);
      },
      (content) => {
        if (shouldApplyGenerationUi()) onModelReasoningChunk?.(content);
      },
      shouldApplyGenerationUi,
    );

    trackSingleChapterGenerationResult({
      chapterId,
      progressMessageKey: `chapter-generate-progress-${result.generation_task_id}`,
      result,
      currentProjectId,
      isPageActiveRef,
      editorForm,
      isEditorOpenRef,
      editingChapterIdRef,
      updateAnalysisTasksMap,
      startPollingTask,
      setRunningSingleChapterTasks,
      setChapterQualityRefreshToken,
      isGenerationRunActive,
    });
    completionTracked = true;
  } catch (error) {
    if (!shouldApplyGenerationUi()) return;
    message.error(`Chapter generation failed: ${getApiErrorMessage(error, 'Unknown error')}`);
  } finally {
    if (shouldApplyGenerationUi()) setIsContinuing(false);
    if (!completionTracked && shouldApplyGenerationUi()) {
      useChapterGenerationUiStore.getState().resetSingleOverlay();
    }
  }
}
