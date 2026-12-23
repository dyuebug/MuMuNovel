import { message, type FormInstance } from 'antd';
import { trackedChapterBatchTaskApi as chapterBatchTaskApi } from '../../../features/chapters/batch-generation/trackedClient';
import type {
  Chapter,
  ChapterQualityMetrics,
  ChapterQualityMetricsSummary,
  CreativeMode,
  PlotStage,
  QualityPreset,
  StoryFocus,
} from '../../../types';
import type { CreationPresetId } from '../../../utils/creationPresetsCore';
import type {
  StoryBeatPlannerDraft,
  StoryCreationSnapshotReason,
  StorySceneOutlineDraft,
} from '../../../utils/storyCreationDraft';
import {
  createInitialBatchProgressState,
  prepareBatchGenerationTaskRequest,
  type BatchGenerateFormValues,
} from './batchGenerationRequest';
import type {
  BatchProgressState,
  BatchTaskMeta,
} from '../../../features/chapters/batch-generation/types';
import type { ChapterBatchBrowserNotifier } from '../../../features/chapters/batch-generation/browserNotification';
import type { ResolveStoryCreationPromptState } from '../../../features/chapters/story-creation/prompt';

export async function startBatchGenerationWorkflow({
  values,
  isCurrent,
  projectId,
  selectedStyleId,
  targetWordCount,
  model,
  creativeMode,
  storyFocus,
  plotStage,
  qualityPreset,
  qualityNotes,
  qualityMetricsSummary,
  batchStoryCreationBriefDraft,
  batchDefaultStoryCreationBrief,
  batchStoryBeatPlannerDraft,
  batchStorySceneOutlineDraft,
  knownStructureChapterCount,
  resolveStoryCreationPromptState,
  resolveCreationPresetByModes,
  saveStoryCreationSnapshot,
  setBatchGenerating,
  setBatchGenerateVisible,
  setBatchTaskId,
  registerTaskMeta,
  setBatchProgress,
  startBatchPolling,
  showBrowserNotification,
}: {
  values: BatchGenerateFormValues;
  isCurrent: () => boolean;
  projectId: string;
  selectedStyleId?: number;
  targetWordCount: number;
  model?: string;
  creativeMode?: CreativeMode;
  storyFocus?: StoryFocus;
  plotStage?: PlotStage;
  qualityPreset?: QualityPreset;
  qualityNotes?: string;
  qualityMetricsSummary?: ChapterQualityMetricsSummary | null;
  batchStoryCreationBriefDraft: string;
  batchDefaultStoryCreationBrief: string;
  batchStoryBeatPlannerDraft: StoryBeatPlannerDraft;
  batchStorySceneOutlineDraft: StorySceneOutlineDraft;
  knownStructureChapterCount?: number | null;
  resolveStoryCreationPromptState: ResolveStoryCreationPromptState;
  resolveCreationPresetByModes: (
    creativeMode?: CreativeMode,
    storyFocus?: StoryFocus,
  ) => Promise<{ id?: CreationPresetId | null } | null | undefined>;
  saveStoryCreationSnapshot: (
    reason: StoryCreationSnapshotReason,
    options?: { silent?: boolean; label?: string },
  ) => Promise<unknown> | void;
  setBatchGenerating: (value: boolean) => void;
  setBatchGenerateVisible: (value: boolean) => void;
  setBatchTaskId: (taskId: string | null) => void;
  registerTaskMeta: (taskId: string, taskMeta: BatchTaskMeta) => void;
  setBatchProgress: (progress: BatchProgressState | null) => void;
  startBatchPolling: (taskId: string) => void;
  showBrowserNotification: ChapterBatchBrowserNotifier;
}): Promise<void> {
  const styleId = values.styleId || selectedStyleId;
  const resolvedTargetWordCount = values.targetWordCount || targetWordCount;

  if (!styleId) {
    message.error('Select a writing style first.');
    return;
  }

  try {
    void saveStoryCreationSnapshot('generate', { silent: true });

    setBatchGenerating(true);
    setBatchGenerateVisible(false);

    const { requestBody, taskMeta } = await prepareBatchGenerationTaskRequest({
      values,
      projectId,
      styleId,
      targetWordCount: resolvedTargetWordCount,
      model,
      creativeMode,
      storyFocus,
      plotStage,
      qualityPreset,
      qualityNotes,
      batchQualityMetricsSummary: qualityMetricsSummary ?? null,
      batchStoryCreationBriefDraft,
      batchDefaultStoryCreationBrief,
      batchStoryBeatPlannerDraft,
      batchStorySceneOutlineDraft,
      knownStructureChapterCount,
      resolveStoryCreationPromptState,
      resolveCreationPresetByModes,
    });

    if (!isCurrent()) return;
    const result = await chapterBatchTaskApi.createBatchGenerateTask(projectId, requestBody);
    registerTaskMeta(result.batch_id, taskMeta);
    if (!isCurrent()) return;

    setBatchTaskId(result.batch_id);
    setBatchProgress(createInitialBatchProgressState({
      startChapterNumber: values.startChapterNumber,
      total: result.chapters_to_generate.length,
      estimatedTimeMinutes: result.estimated_time_minutes,
    }));

    message.success(`Batch generation started. ETA ${result.estimated_time_minutes} min.`);
    showBrowserNotification(
      'Batch generation started',
      `Started ${result.chapters_to_generate.length} chapters. ETA ${result.estimated_time_minutes} min.`,
      'info',
    );

    startBatchPolling(result.batch_id);
  } catch (error: unknown) {
    if (!isCurrent()) return;
    const err = error as Error;
    message.error('Batch generation failed: ' + (err.message || 'Unknown error'));
    setBatchGenerating(false);
    setBatchGenerateVisible(false);
  }
}


export async function openBatchGenerationWorkflow({
  batchGenerating,
  isCurrent,
  firstIncompleteChapter,
  canGenerateChapter,
  getGenerateDisabledReason,
  loadAvailableModels,
  resetBatchStoryCreationCockpit,
  setBatchSelectedModel,
  setBatchSelectedPlotStage,
  projectDefaultPlotStage,
  inferPlotStage,
  knownStructureChapterCount,
  batchForm,
  selectedStyleId,
  cachedWordCount,
  setBatchGenerateVisible,
}: {
  batchGenerating: boolean;
  isCurrent: () => boolean;
  firstIncompleteChapter?: Chapter;
  canGenerateChapter: (chapter: Chapter) => boolean;
  getGenerateDisabledReason: (chapter: Chapter) => string;
  loadAvailableModels: () => Promise<string | null | undefined>;
  resetBatchStoryCreationCockpit: () => void;
  setBatchSelectedModel: (value: string | undefined) => void;
  setBatchSelectedPlotStage: (value: PlotStage | undefined) => void;
  projectDefaultPlotStage?: PlotStage;
  inferPlotStage: (options: {
    chapterNumber?: number | null;
    totalChapters?: number | null;
    presetId?: CreationPresetId | null;
    storyFocus?: StoryFocus;
    metrics?: ChapterQualityMetrics | null;
  }) => Promise<PlotStage | undefined>;
  knownStructureChapterCount?: number | null;
  batchForm: FormInstance;
  selectedStyleId?: number;
  cachedWordCount: number;
  setBatchGenerateVisible: (value: boolean) => void;
}): Promise<void> {
  if (batchGenerating) {
    message.info('Batch generation is already running.');
    return;
  }

  if (!firstIncompleteChapter) {
    message.info('No remaining chapters to generate.');
    return;
  }

  if (!canGenerateChapter(firstIncompleteChapter)) {
    const reason = getGenerateDisabledReason(firstIncompleteChapter);
    message.warning(reason);
    return;
  }

  const defaultModel = await loadAvailableModels();
  if (!isCurrent()) return;

  resetBatchStoryCreationCockpit();
  setBatchSelectedModel(defaultModel || undefined);
  setBatchSelectedPlotStage(projectDefaultPlotStage);

  if (!projectDefaultPlotStage) {
    const inferredStage = await inferPlotStage({
      chapterNumber: firstIncompleteChapter.chapter_number,
      totalChapters: knownStructureChapterCount,
    });
    if (!isCurrent()) return;
    setBatchSelectedPlotStage(inferredStage);
  }

  batchForm.setFieldsValue({
    startChapterNumber: firstIncompleteChapter.chapter_number,
    count: 5,
    enableAnalysis: true,
    styleId: selectedStyleId,
    targetWordCount: cachedWordCount,
  });

  setBatchGenerateVisible(true);
}

export async function cancelBatchGenerationWorkflow({
  batchTaskId,
  projectId,
  isCurrent,
}: {
  batchTaskId: string | null;
  projectId?: string;
  isCurrent: () => boolean;
}): Promise<void> {
  if (!batchTaskId || !isCurrent()) return;
  try {
    await chapterBatchTaskApi.cancelBatchGenerateTask(batchTaskId, projectId);
    if (isCurrent()) message.success('批量生成已取消。');
  } catch (error) {
    if (isCurrent()) message.error('取消批量生成失败：' + ((error as Error).message || '未知错误'));
  }
}
