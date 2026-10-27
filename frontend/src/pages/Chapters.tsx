import { Suspense, lazy, useState, useEffect, useRef, useMemo, useCallback } from 'react';
import { useLocation } from 'react-router-dom';

import { Button, Modal, Form, message, Space, Tag, Card, Typography, Row, Col, Divider, theme } from 'antd';

import { DownloadOutlined, RocketOutlined, BookOutlined, PlusOutlined } from '@ant-design/icons';
import { useShallow } from 'zustand/react/shallow';

import { useStore } from '../store';
import { useChapterGenerationUiStore } from '../store/chapterGenerationUi';
import { useChapterCommands } from '../features/chapters/commands';
import { useChapterQueries } from '../features/chapters/queries';
import { useChapterGenerationWorkflow } from '../features/chapters/workflows/generationWorkflow';
import type { Chapter, ChapterUpdate, WritingStyle, ExpansionPlanData, ChapterQualityMetrics, CreativeMode, PlotStage, QualityPreset, StoryFocus } from '../types';
import type { ChapterBatchGenerateModalProps } from '../components/ChapterBatchGenerateModal';
import type { ChapterEditorModalContentData } from '../components/ChapterEditorModalContent';
import type { ChapterEditorAiSectionSectionProps } from '../components/ChapterEditorAiSection';
import ChapterAnalysisEntry from '../components/ChapterAnalysisEntry';
import ChapterBasicModalEntry from '../components/ChapterBasicModalEntry';
import ChapterBatchGenerateModalEntry from '../components/ChapterBatchGenerateModalEntry';
import ChapterBatchProgressEntry from '../components/ChapterBatchProgressEntry';
import { useBackgroundTaskOutputStream } from '../hooks/useBackgroundTaskOutputStream';
import { useModelOutputStream } from '../hooks/useModelOutputStream';
import ChapterListSection from '../components/ChapterListSection';
import ChapterPlanEditorEntry from '../components/ChapterPlanEditorEntry';
import ChapterReaderEntry from '../components/ChapterReaderEntry';
import FloatingIndexPanelEntry from '../components/FloatingIndexPanelEntry';
import SingleChapterGenerationOverlayEntry from '../components/SingleChapterGenerationOverlayEntry';
import WorkflowEntryFallback from '../components/WorkflowEntryFallback';

import {
  type CreationPresetId,
  type StoryAcceptanceCard,
  type StoryCharacterArcCard,
  type StoryCreationControlCard,
  type StoryExecutionChecklist,
  type StoryObjectiveCard,
  type StoryRepairPromptPayload,
  type StoryRepairTargetCard,
  type StoryRepetitionRiskCard,
  type StoryResultCard,
} from '../utils/creationPresetsCore';
import {
  getCachedWordCount,
} from '../utils/storyCreationWordCount';
import {
  buildStorySceneOutlineSuggestion,
  STORY_CREATION_PROMPT_WARN_THRESHOLD,
} from '../utils/storyCreationPrompt';
import {
  CREATIVE_MODE_OPTIONS,
  STORY_FOCUS_OPTIONS,
} from '../utils/generationPreferenceOptions';
import {
  EMPTY_STORY_BEAT_PLANNER_DRAFT,
  EMPTY_STORY_SCENE_OUTLINE_DRAFT,
  areStoryBeatPlannerDraftsEqual,
  areStorySceneOutlineDraftsEqual,
  type StoryBeatPlannerDraft,
  type StoryCreationSnapshot,
  type StoryCreationSnapshotReason,
  type StorySceneOutlineDraft,
} from '../utils/storyCreationDraft';
import {
  startSingleChapterGenerationWorkflow,
} from './chapterSingleGenerationHelpers';
import { refreshChapterProjectPageData } from '../features/chapters/workflows/generationDataRefresh';
import { useChapterCompletedTaskRefreshes } from '../features/chapters/hooks/useChapterCompletedTaskRefreshes';
import { useChapterAnalysisTaskCoordinator } from '../features/chapters/hooks/useChapterAnalysisTaskCoordinator';
import { useChapterBatchGenerationSession } from '../features/chapters/hooks/useChapterBatchGenerationSession';
import { useChapterListViewModel } from '../features/chapters/hooks/useChapterListViewModel';
import { buildChapterGenerationAvailability } from '../features/chapters/generationAvailability';
import {
  buildBatchGenerationCheckpointHint,
} from '../features/chapters/batch-generation/checkpoint';
import type { BatchProgressState } from '../features/chapters/batch-generation/types';
import { createChapterBatchBrowserNotifier } from '../features/chapters/batch-generation/browserNotification';
import {
  useStoryCreationPersistenceSession,
  type StoryCreationRestoreContext,
} from '../features/chapters/hooks/useStoryCreationPersistenceSession';
import type { BatchGenerateFormValues } from './chapterBatchGenerationRequestHelpers';
import {
  cancelBatchGenerationWorkflow,
  openBatchGenerationWorkflow,
  startBatchGenerationWorkflow,
} from './chapterBatchGenerationWorkflowHelpers';
import {
  closeAnalysisWorkflow,
} from './chapterAnalysisTaskCoordinationHelpers';
import {
  deleteChapterWithRefreshWorkflow,
  initializeChapterProjectWorkflow,
  reloadChapterProjectWorkflow,
} from './chapterProjectCoordinationHelpers';
import { queueDeferredBatchAnalysis } from './chapterDeferredBatchAnalysisHelpers';
import {
  confirmChapterExportWorkflow,
  openExpansionPlanPreviewWorkflow,
  openManualCreateChapterWorkflow,
  openSingleChapterGenerateWorkflow,
} from './chapterActionDialogCoordinationHelpers';
import {
  loadChapterWritingStyles,
} from './chapterWritingStyleLoadHelpers';
import {
  loadChapterAvailableModels,
  type ModelOption,
} from './chapterModelLoadHelpers';
import { syncStoryCreationAutoDrafts } from '../features/chapters/story-creation/autoSync';
import {
  persistBatchStoryCreationDraftWorkflow,
  persistSingleStoryCreationDraftWorkflow,
  restoreBatchStoryCreationPersistenceWorkflow,
  restoreSingleStoryCreationPersistenceWorkflow,
} from '../features/chapters/story-creation/persistence';
import {
  copyStoryCreationPrompt,
  resolveStoryCreationPromptState,
} from '../features/chapters/story-creation/prompt';
import { designDisplayFont } from '../theme/themeConfig';

const { Title, Paragraph, Text } = Typography;
import { buildStoryCreationDerivedState } from '../features/chapters/story-creation/derivedState';
import {
  applyBatchStoryCreationSnapshotWorkflow,
  applySingleStoryCreationSnapshotWorkflow,
  deleteBatchStoryCreationSnapshotWorkflow,
  deleteSingleStoryCreationSnapshotWorkflow,
  saveBatchStoryCreationSnapshotWorkflow,
  saveSingleStoryCreationSnapshotWorkflow,
} from '../features/chapters/story-creation/snapshotWorkflows';
import { openChapterEditorWorkflow } from './chapterEditorOpenHelpers';
import { openChapterModalWorkflow } from './chapterModalOpenHelpers';
import { submitChapterModalWorkflow } from './chapterModalSubmitHelpers';
import {
  closeChapterEditor,
  submitChapterEditorWorkflow,
} from './chapterEditorLifecycleHelpers';
import {
  closeChapterReader,
  loadReaderChapter,
  openChapterReader,
} from './chapterReaderLifecycleHelpers';
import { buildChapterReaderModalState } from './chapterReaderModalHelpers';
import {
  closeChapterPlanEditor,
  openChapterPlanEditor,
  saveChapterPlan,
} from './chapterPlanEditorLifecycleHelpers';
import { buildChapterPlanEditorData } from './chapterPlanEditorDataHelpers';
import { useFloatingIndexPanelBindings } from '../hooks/useFloatingIndexPanelBindings';
import { selectChapterListItem } from './chapterSelectionHelpers';
import { buildChapterPlanEditorModalState } from './chapterPlanEditorModalHelpers';



type SingleStoryPresetState = {
  singleStoryAcceptanceCard?: StoryAcceptanceCard;
  singleStoryCharacterArcCard?: StoryCharacterArcCard;
  singleStoryCreationControlCard?: StoryCreationControlCard;
  singleStoryExecutionChecklist?: StoryExecutionChecklist;
  singleStoryObjectiveCard?: StoryObjectiveCard;
  singleStoryRepairPayload?: StoryRepairPromptPayload;
  singleStoryRepairTargetCard?: StoryRepairTargetCard;
  singleStoryRepetitionRiskCard?: StoryRepetitionRiskCard;
  singleStoryResultCard?: StoryResultCard;
};

const EMPTY_SINGLE_STORY_PRESET_STATE: SingleStoryPresetState = {};

const LazyChapterEditorModalContent = lazy(() => import('../components/ChapterEditorModalContent'));

const loadStoryCreationPersistence = () => import('../utils/storyCreationPersistence');

const normalizeWritingStyleOptions = (styles: WritingStyle[]): WritingStyle[] => {
  const seenStyleIds = new Set<number>();
  const normalizedStyles: WritingStyle[] = [];

  styles.forEach((style) => {
    if (!Number.isFinite(style.id) || seenStyleIds.has(style.id)) {
      return;
    }

    seenStyleIds.add(style.id);
    normalizedStyles.push(style);
  });

  return normalizedStyles;
};

const areWritingStylesEqual = (leftStyles: WritingStyle[], rightStyles: WritingStyle[]): boolean => (
  leftStyles.length === rightStyles.length
  && leftStyles.every((style, index) => {
    const rightStyle = rightStyles[index];
    return Boolean(rightStyle)
      && style.id === rightStyle.id
      && style.name === rightStyle.name
      && style.is_default === rightStyle.is_default
      && style.updated_at === rightStyle.updated_at;
  })
);

const MANUAL_STORY_CREATION_BRIEF_SENTINEL = '__manual_story_creation_brief__';

const buildSingleStoryCreationDraftStorageKey = (projectId: string, chapterId: string): string => (
  `${projectId}::single::${chapterId}`
);

const buildBatchStoryCreationDraftStorageKey = (projectId: string): string => (
  `${projectId}::batch`
);

export default function Chapters() {
  const location = useLocation();
  const { token } = theme.useToken();

  const {
    currentProjectId,
    currentProjectTitle,
    currentProjectOutlineMode,
    currentProjectNarrativePerspective,
    projectDefaultCreativeMode,
    projectDefaultStoryFocus,
    projectDefaultPlotStage,
    projectDefaultStoryCreationBriefRaw,
    projectDefaultQualityPreset,
    projectDefaultQualityNotesRaw,
  } = useStore(useShallow((state) => ({
    currentProjectId: state.currentProject?.id ?? null,
    currentProjectTitle: state.currentProject?.title ?? '',
    currentProjectOutlineMode: state.currentProject?.outline_mode ?? null,
    currentProjectNarrativePerspective: state.currentProject?.narrative_perspective ?? '',
    projectDefaultCreativeMode: state.currentProject?.default_creative_mode,
    projectDefaultStoryFocus: state.currentProject?.default_story_focus,
    projectDefaultPlotStage: state.currentProject?.default_plot_stage,
    projectDefaultStoryCreationBriefRaw: state.currentProject?.default_story_creation_brief ?? '',
    projectDefaultQualityPreset: state.currentProject?.default_quality_preset,
    projectDefaultQualityNotesRaw: state.currentProject?.default_quality_notes ?? '',
  })));
  const projectDefaultStoryCreationBrief = projectDefaultStoryCreationBriefRaw.trim();
  const projectDefaultQualityNotes = projectDefaultQualityNotesRaw.trim();

  const chapters = useStore((state) => state.chapters);

  const outlines = useStore((state) => state.outlines);

  const setCurrentChapter = useStore((state) => state.setCurrentChapter);

  const setCurrentProject = useStore((state) => state.setCurrentProject);

  const [modal, contextHolder] = Modal.useModal();

  const [isModalOpen, setIsModalOpen] = useState(false);

  const [isEditorOpen, setIsEditorOpen] = useState(false);

  const [isContinuing, setIsContinuing] = useState(false);

  const [editingId, setEditingId] = useState<string | null>(null);

  const editingChapterIdRef = useRef<string | null>(null);

  const isEditorOpenRef = useRef(false);
  const isPageActiveRef = useRef(true);

  const [runningSingleChapterTasks, setRunningSingleChapterTasks] = useState<Record<string, string>>({});
  const projectDataRefreshFlightRef = useRef<{
    projectId: string;
    promise: Promise<void>;
  } | null>(null);

  const [form] = Form.useForm();

  const [editorForm] = Form.useForm<ChapterUpdate>();

  const [isMobile, setIsMobile] = useState(window.innerWidth <= 768);

  const [writingStyles, setWritingStyles] = useState<WritingStyle[]>([]);

  const [selectedStyleId, setSelectedStyleId] = useState<number | undefined>();

  const [targetWordCount, setTargetWordCount] = useState<number>(getCachedWordCount);

  const [availableModels, setAvailableModels] = useState<ModelOption[]>([]);
  const [selectedModel, setSelectedModel] = useState<string | undefined>();
  const [batchSelectedModel, setBatchSelectedModel] = useState<string | undefined>(); // batch generation model
  const [temporaryNarrativePerspective, setTemporaryNarrativePerspective] = useState<string | undefined>(); // temporary narrative perspective
  const [selectedCreativeMode, setSelectedCreativeMode] = useState<CreativeMode | undefined>();
  const [batchSelectedCreativeMode, setBatchSelectedCreativeMode] = useState<CreativeMode | undefined>();
  const [selectedStoryFocus, setSelectedStoryFocus] = useState<StoryFocus | undefined>();
  const [batchSelectedStoryFocus, setBatchSelectedStoryFocus] = useState<StoryFocus | undefined>();
  const [selectedPlotStage, setSelectedPlotStage] = useState<PlotStage | undefined>();
  const [batchSelectedPlotStage, setBatchSelectedPlotStage] = useState<PlotStage | undefined>();
  const [selectedQualityPreset, setSelectedQualityPreset] = useState<QualityPreset | undefined>();
  const [batchSelectedQualityPreset, setBatchSelectedQualityPreset] = useState<QualityPreset | undefined>();
  const [selectedQualityNotes, setSelectedQualityNotes] = useState('');
  const [batchSelectedQualityNotes, setBatchSelectedQualityNotes] = useState('');
  const [singleStoryCreationBriefDraft, setSingleStoryCreationBriefDraft] = useState('');
  const [batchStoryCreationBriefDraft, setBatchStoryCreationBriefDraft] = useState('');
  const [singleStoryBeatPlannerDraft, setSingleStoryBeatPlannerDraft] = useState<StoryBeatPlannerDraft>(EMPTY_STORY_BEAT_PLANNER_DRAFT);
  const [batchStoryBeatPlannerDraft, setBatchStoryBeatPlannerDraft] = useState<StoryBeatPlannerDraft>(EMPTY_STORY_BEAT_PLANNER_DRAFT);
  const [singleStorySceneOutlineDraft, setSingleStorySceneOutlineDraft] = useState<StorySceneOutlineDraft>(EMPTY_STORY_SCENE_OUTLINE_DRAFT);
  const [batchStorySceneOutlineDraft, setBatchStorySceneOutlineDraft] = useState<StorySceneOutlineDraft>(EMPTY_STORY_SCENE_OUTLINE_DRAFT);
  const [batchSystemStoryCreationBrief, setBatchSystemStoryCreationBrief] = useState('');
  const [batchSystemStoryBeatPlanner, setBatchSystemStoryBeatPlanner] = useState<StoryBeatPlannerDraft>(EMPTY_STORY_BEAT_PLANNER_DRAFT);
  const [batchSuggestedStorySceneOutline, setBatchSuggestedStorySceneOutline] = useState<StorySceneOutlineDraft>(EMPTY_STORY_SCENE_OUTLINE_DRAFT);
  const [analysisVisible, setAnalysisVisible] = useState(false);
  const singleStoryCreationAutoBriefRef = useRef('');
  const batchStoryCreationAutoBriefRef = useRef('');
  const singleStoryBeatPlannerAutoRef = useRef<StoryBeatPlannerDraft>(EMPTY_STORY_BEAT_PLANNER_DRAFT);
  const batchStoryBeatPlannerAutoRef = useRef<StoryBeatPlannerDraft>(EMPTY_STORY_BEAT_PLANNER_DRAFT);
  const singleStorySceneOutlineAutoRef = useRef<StorySceneOutlineDraft>(EMPTY_STORY_SCENE_OUTLINE_DRAFT);
  const batchStorySceneOutlineAutoRef = useRef<StorySceneOutlineDraft>(EMPTY_STORY_SCENE_OUTLINE_DRAFT);
  const chaptersByIdRef = useRef<Record<string, Chapter>>({});

  const [singleStoryPresetState, setSingleStoryPresetState] = useState<SingleStoryPresetState>(EMPTY_SINGLE_STORY_PRESET_STATE);
  const {
    singleStoryAcceptanceCard,
    singleStoryCharacterArcCard,
    singleStoryCreationControlCard,
    singleStoryExecutionChecklist,
    singleStoryObjectiveCard,
    singleStoryRepairTargetCard,
    singleStoryRepetitionRiskCard,
    singleStoryResultCard,
  } = singleStoryPresetState;

  const resolveCreationPresetById = useCallback(async (presetId?: CreationPresetId | null) => {
    const { getCreationPresetById } = await import('../utils/creationPresetsCore');
    return getCreationPresetById(presetId);
  }, []);

  const resolveCreationPresetByModes = useCallback(async (
    creativeMode?: CreativeMode,
    storyFocus?: StoryFocus,
  ) => {
    const { getCreationPresetByModes } = await import('../utils/creationPresetsCore');
    return getCreationPresetByModes(creativeMode, storyFocus);
  }, []);

  const inferPlotStage = useCallback(async (options: {
    chapterNumber?: number | null;
    totalChapters?: number | null;
    presetId?: CreationPresetId | null;
    storyFocus?: StoryFocus;
    metrics?: ChapterQualityMetrics | null;
  }) => {
    const { inferCreationPlotStage } = await import('../utils/creationPresetsCore');
    return inferCreationPlotStage(options);
  }, []);

  const applySingleCreationPreset = useCallback(async (presetId: CreationPresetId) => {
    const preset = await resolveCreationPresetById(presetId);
    if (!preset) return;
    setSelectedCreativeMode(preset.creativeMode);
    setSelectedStoryFocus(preset.storyFocus);
  }, [resolveCreationPresetById]);

  const applyBatchCreationPreset = useCallback(async (presetId: CreationPresetId) => {
    const preset = await resolveCreationPresetById(presetId);
    if (!preset) return;
    setBatchSelectedCreativeMode(preset.creativeMode);
    setBatchSelectedStoryFocus(preset.storyFocus);
  }, [resolveCreationPresetById]);
  const [analysisChapterId, setAnalysisChapterId] = useState<string | null>(null);


  const currentProjectIdRef = useRef<string | null>(null);



  const [readerVisible, setReaderVisible] = useState(false);

  const [readingChapter, setReadingChapter] = useState<Chapter | null>(null);




  const [planEditorVisible, setPlanEditorVisible] = useState(false);

  const [editingPlanChapter, setEditingPlanChapter] = useState<Chapter | null>(null);




  const [chapterQualityMetrics, setChapterQualityMetrics] = useState<ChapterQualityMetrics | null>(null);
  const [chapterQualityRefreshToken, setChapterQualityRefreshToken] = useState(0);

  const [batchGenerateVisible, setBatchGenerateVisible] = useState(false);
  const [batchGenerating, setBatchGenerating] = useState(false);
  const [batchTaskId, setBatchTaskId] = useState<string | null>(null);
  const batchModelOutput = useBackgroundTaskOutputStream(batchGenerating ? batchTaskId : null);
  const singleModelOutput = useModelOutputStream();
  const singleGenerationRunRef = useRef(0);
  const [batchForm] = Form.useForm();
  const [manualCreateForm] = Form.useForm();
  const batchStartChapterNumber = Form.useWatch('startChapterNumber', batchForm) as number | undefined;
  const batchEnableAnalysis = Form.useWatch('enableAnalysis', batchForm) as boolean | undefined;
  const singleGenerationOverlayLoading = useChapterGenerationUiStore((state) => state.singleOverlay.loading);
  const shouldTrackBatchQualityMetricsSummary = batchGenerateVisible && !batchGenerating;
  const batchQualityMetricsSummary = useChapterGenerationUiStore(useCallback(
    (state) => (
      shouldTrackBatchQualityMetricsSummary
        ? state.batchProgress?.quality_metrics_summary ?? null
        : null
    ),
    [shouldTrackBatchQualityMetricsSummary],
  ));
  const setBatchProgress = useCallback(
    (progress: BatchProgressState | null) => {
      useChapterGenerationUiStore.getState().setBatchProgress(progress);
    },
    [],
  );

  const maxKnownChapterNumber = useMemo(
    () => chapters.reduce((maxValue, chapter) => Math.max(maxValue, chapter.chapter_number || 0), 0),
    [chapters],
  );

  const knownStructureChapterCount = useMemo(
    () => Math.max(maxKnownChapterNumber, outlines.length),
    [maxKnownChapterNumber, outlines.length],
  );

  const currentEditingChapter = useMemo(
    () => chapters.find((chapter) => chapter.id === editingId),
    [chapters, editingId],
  );


  const singleStoryCreationDraftStorageKey = useMemo(
    () => (currentProjectId && currentEditingChapter?.id
      ? buildSingleStoryCreationDraftStorageKey(currentProjectId, currentEditingChapter.id)
      : null),
    [currentProjectId, currentEditingChapter?.id],
  );

  const batchStoryCreationDraftStorageKey = useMemo(
    () => (currentProjectId ? buildBatchStoryCreationDraftStorageKey(currentProjectId) : null),
    [currentProjectId],
  );

  const resetSingleStoryCreationCockpit = useCallback((chapterNumber?: number | null) => {
    singleStoryCreationAutoBriefRef.current = '';
    singleStoryBeatPlannerAutoRef.current = { ...EMPTY_STORY_BEAT_PLANNER_DRAFT };
    singleStorySceneOutlineAutoRef.current = { ...EMPTY_STORY_SCENE_OUTLINE_DRAFT };
    setTemporaryNarrativePerspective(undefined);
    setSelectedCreativeMode(projectDefaultCreativeMode);
    setSelectedStoryFocus(projectDefaultStoryFocus);
    setSelectedPlotStage(projectDefaultPlotStage);
    setSelectedQualityPreset(projectDefaultQualityPreset);
    setSelectedQualityNotes(projectDefaultQualityNotes);

    if (!projectDefaultPlotStage) {
      void inferPlotStage({
        chapterNumber: chapterNumber ?? undefined,
        totalChapters: knownStructureChapterCount,
      }).then((stage) => {
        setSelectedPlotStage(stage);
      });
    }

    setSingleStoryCreationBriefDraft(projectDefaultStoryCreationBrief);
    setSingleStoryBeatPlannerDraft({ ...EMPTY_STORY_BEAT_PLANNER_DRAFT });
    setSingleStorySceneOutlineDraft({ ...EMPTY_STORY_SCENE_OUTLINE_DRAFT });
  }, [
    inferPlotStage,
    knownStructureChapterCount,
    projectDefaultCreativeMode,
    projectDefaultPlotStage,
    projectDefaultQualityNotes,
    projectDefaultQualityPreset,
    projectDefaultStoryCreationBrief,
    projectDefaultStoryFocus,
  ]);

  const resetBatchStoryCreationCockpit = useCallback(() => {
    batchStoryCreationAutoBriefRef.current = '';
    batchStoryBeatPlannerAutoRef.current = { ...EMPTY_STORY_BEAT_PLANNER_DRAFT };
    batchStorySceneOutlineAutoRef.current = { ...EMPTY_STORY_SCENE_OUTLINE_DRAFT };
    setBatchSelectedCreativeMode(projectDefaultCreativeMode);
    setBatchSelectedStoryFocus(projectDefaultStoryFocus);
    setBatchSelectedPlotStage(projectDefaultPlotStage);
    setBatchSelectedQualityPreset(projectDefaultQualityPreset);
    setBatchSelectedQualityNotes(projectDefaultQualityNotes);
    setBatchStoryCreationBriefDraft(projectDefaultStoryCreationBrief);
    setBatchStoryBeatPlannerDraft({ ...EMPTY_STORY_BEAT_PLANNER_DRAFT });
    setBatchStorySceneOutlineDraft({ ...EMPTY_STORY_SCENE_OUTLINE_DRAFT });
  }, [
    projectDefaultCreativeMode,
    projectDefaultPlotStage,
    projectDefaultQualityNotes,
    projectDefaultQualityPreset,
    projectDefaultStoryCreationBrief,
    projectDefaultStoryFocus,
  ]);

  const applyInferredSinglePlotStage = useCallback(async () => {
    const activeSingleCreationPreset = await resolveCreationPresetByModes(selectedCreativeMode, selectedStoryFocus);
    const inferredStage = await inferPlotStage({
      chapterNumber: currentEditingChapter?.chapter_number,
      totalChapters: knownStructureChapterCount,
      presetId: activeSingleCreationPreset?.id,
      storyFocus: selectedStoryFocus,
      metrics: chapterQualityMetrics,
    });
    setSelectedPlotStage(inferredStage);
  }, [chapterQualityMetrics, currentEditingChapter?.chapter_number, inferPlotStage, knownStructureChapterCount, resolveCreationPresetByModes, selectedCreativeMode, selectedStoryFocus]);

  const applyInferredBatchPlotStage = useCallback(async () => {
    const activeBatchCreationPreset = await resolveCreationPresetByModes(batchSelectedCreativeMode, batchSelectedStoryFocus);
    const inferredStage = await inferPlotStage({
      chapterNumber: batchStartChapterNumber,
      totalChapters: knownStructureChapterCount,
      presetId: activeBatchCreationPreset?.id,
      storyFocus: batchSelectedStoryFocus,
      metrics: chapterQualityMetrics,
    });
    setBatchSelectedPlotStage(inferredStage);
  }, [batchSelectedCreativeMode, batchSelectedStoryFocus, batchStartChapterNumber, chapterQualityMetrics, inferPlotStage, knownStructureChapterCount, resolveCreationPresetByModes]);


  const loadSingleStoryPresetState = useCallback(async () => {
    const [{ buildSingleStoryPresetState }, activeSingleCreationPreset] = await Promise.all([
      import('../utils/singleStoryDerived'),
      resolveCreationPresetByModes(selectedCreativeMode, selectedStoryFocus),
    ]);

    return buildSingleStoryPresetState({
      activePresetId: activeSingleCreationPreset?.id,
      chapterNumber: currentEditingChapter?.chapter_number,
      chapterQualityMetrics,
      knownStructureChapterCount,
      selectedCreativeMode,
      selectedPlotStage,
      selectedStoryFocus,
    });
  }, [
    chapterQualityMetrics,
    currentEditingChapter?.chapter_number,
    knownStructureChapterCount,
    resolveCreationPresetByModes,
    selectedCreativeMode,
    selectedPlotStage,
    selectedStoryFocus,
  ]);

  useEffect(() => {
    singleStoryPresetRequestIdRef.current += 1;
    const requestId = singleStoryPresetRequestIdRef.current;

    if (!isEditorOpen) {
      return () => {
        singleStoryPresetRequestIdRef.current += 1;
      };
    }

    void loadSingleStoryPresetState()
      .then((nextState) => {
        if (!isPageActiveRef.current || singleStoryPresetRequestIdRef.current !== requestId || !isEditorOpenRef.current) {
          return;
        }

        setSingleStoryPresetState(nextState);
      })
      .catch((error) => {
        if (isPageActiveRef.current && singleStoryPresetRequestIdRef.current === requestId) {
          console.error('Failed to load single-story preset state.', error);
        }
      });

    return () => {
      singleStoryPresetRequestIdRef.current += 1;
    };
  }, [isEditorOpen, loadSingleStoryPresetState]);

useEffect(() => {
  batchStoryPresetRequestIdRef.current += 1;
  const requestId = batchStoryPresetRequestIdRef.current;

  void Promise.all([
    import('../utils/creationPresetsBatch'),
    resolveCreationPresetByModes(batchSelectedCreativeMode, batchSelectedStoryFocus),
  ]).then(([{
    buildBatchSuggestedStorySceneOutline,
    buildBatchSystemStoryBeatPlanner,
    buildBatchSystemStoryCreationBriefFromSummary,
  }, activeBatchCreationPreset]) => {
    if (!isPageActiveRef.current || batchStoryPresetRequestIdRef.current !== requestId) {
      return;
    }

    const nextBatchSystemStoryCreationBrief = buildBatchSystemStoryCreationBriefFromSummary(
      batchQualityMetricsSummary,
      batchSelectedCreativeMode,
      batchSelectedStoryFocus,
      {
        plotStage: batchSelectedPlotStage,
        chapterNumber: batchStartChapterNumber,
        totalChapters: knownStructureChapterCount,
        activePresetId: activeBatchCreationPreset?.id,
      },
    );
    const nextBatchSystemStoryBeatPlanner = buildBatchSystemStoryBeatPlanner(
      batchSelectedCreativeMode,
      batchSelectedStoryFocus,
      { plotStage: batchSelectedPlotStage },
    );
    const nextBatchSuggestedStorySceneOutline = buildBatchSuggestedStorySceneOutline(
      batchStoryBeatPlannerDraft,
      batchSelectedCreativeMode,
      batchSelectedStoryFocus,
      { plotStage: batchSelectedPlotStage },
    );

    setBatchSystemStoryCreationBrief((previousBrief) => (
      previousBrief === nextBatchSystemStoryCreationBrief ? previousBrief : nextBatchSystemStoryCreationBrief
    ));
    setBatchSystemStoryBeatPlanner((previousPlanner) => (
      areStoryBeatPlannerDraftsEqual(previousPlanner, nextBatchSystemStoryBeatPlanner)
        ? previousPlanner
        : nextBatchSystemStoryBeatPlanner
    ));
    setBatchSuggestedStorySceneOutline((previousOutline) => (
      areStorySceneOutlineDraftsEqual(previousOutline, nextBatchSuggestedStorySceneOutline)
        ? previousOutline
        : nextBatchSuggestedStorySceneOutline
    ));
  }).catch((error) => {
    if (isPageActiveRef.current && batchStoryPresetRequestIdRef.current === requestId) {
      console.error('Failed to load batch-story preset state.', error);
    }
  });

  return () => {
    batchStoryPresetRequestIdRef.current += 1;
  };
}, [
  batchQualityMetricsSummary,
  batchSelectedCreativeMode,
  batchSelectedPlotStage,
  batchSelectedStoryFocus,
  batchStartChapterNumber,
  batchStoryBeatPlannerDraft,
  knownStructureChapterCount,
  resolveCreationPresetByModes,
]);

const singleSystemStoryBeatPlanner = useMemo<StoryBeatPlannerDraft>(() => ({
  openingHook: singleStoryObjectiveCard?.hook || singleStoryExecutionChecklist?.opening || '',
  chapterGoal: singleStoryObjectiveCard?.objective || singleStoryResultCard?.progress || '',
  conflictPressure: singleStoryObjectiveCard?.obstacle || singleStoryExecutionChecklist?.pressure || '',
  turningPoint: singleStoryObjectiveCard?.turn || singleStoryExecutionChecklist?.pivot || '',
  endingHook: singleStoryExecutionChecklist?.closing || singleStoryResultCard?.fallout || '',
}), [singleStoryExecutionChecklist, singleStoryObjectiveCard, singleStoryResultCard]);

const singleSuggestedStorySceneOutline = useMemo<StorySceneOutlineDraft>(() => buildStorySceneOutlineSuggestion({
  beatPlanner: singleStoryBeatPlannerDraft,
  objective: singleStoryObjectiveCard,
  result: singleStoryResultCard,
  acceptance: singleStoryAcceptanceCard,
}), [singleStoryAcceptanceCard, singleStoryBeatPlannerDraft, singleStoryObjectiveCard, singleStoryResultCard]);

const singleSystemStoryCreationBrief = singleStoryCreationControlCard?.promptBrief ?? '';

const singleStoryCreationDerivedState = useMemo(
  () => (
    isEditorOpen
      ? buildStoryCreationDerivedState({
        scope: 'single',
        creativeMode: selectedCreativeMode,
        storyFocus: selectedStoryFocus,
        plotStage: selectedPlotStage,
        narrativePerspective: temporaryNarrativePerspective,
        storyCreationBriefDraft: singleStoryCreationBriefDraft,
        systemStoryCreationBrief: singleSystemStoryCreationBrief,
        projectDefaultStoryCreationBrief,
        beatPlannerDraft: singleStoryBeatPlannerDraft,
        systemBeatPlannerDraft: singleSystemStoryBeatPlanner,
        sceneOutlineDraft: singleStorySceneOutlineDraft,
        suggestedSceneOutlineDraft: singleSuggestedStorySceneOutline,
        storageKey: singleStoryCreationDraftStorageKey,
        hasChapterContext: Boolean(currentEditingChapter),
        resolveStoryCreationPromptState,
      })
      : buildStoryCreationDerivedState({
        scope: 'single',
        creativeMode: undefined,
        storyFocus: undefined,
        plotStage: undefined,
        narrativePerspective: undefined,
        storyCreationBriefDraft: '',
        systemStoryCreationBrief: '',
        projectDefaultStoryCreationBrief: '',
        beatPlannerDraft: EMPTY_STORY_BEAT_PLANNER_DRAFT,
        systemBeatPlannerDraft: EMPTY_STORY_BEAT_PLANNER_DRAFT,
        sceneOutlineDraft: EMPTY_STORY_SCENE_OUTLINE_DRAFT,
        suggestedSceneOutlineDraft: EMPTY_STORY_SCENE_OUTLINE_DRAFT,
        storageKey: null,
        hasChapterContext: false,
        resolveStoryCreationPromptState,
      })
  ),
  [
    currentEditingChapter,
    isEditorOpen,
    projectDefaultStoryCreationBrief,
    selectedCreativeMode,
    selectedPlotStage,
    selectedStoryFocus,
    singleStoryBeatPlannerDraft,
    singleStoryCreationBriefDraft,
    singleStoryCreationDraftStorageKey,
    singleStorySceneOutlineDraft,
    singleSuggestedStorySceneOutline,
    singleSystemStoryBeatPlanner,
    singleSystemStoryCreationBrief,
    temporaryNarrativePerspective,
  ],
);

const {
  defaultBrief: singleDefaultStoryCreationBrief,
  resolvedBrief: resolvedSingleStoryCreationBrief,
  promptLayerLabels: singleStoryCreationPromptLayerLabels,
  promptCharCount: singleStoryCreationPromptCharCount,
  isPromptVerbose: isSingleStoryCreationPromptVerbose,
  isBriefCustomized: isSingleStoryCreationBriefCustomized,
  isBeatPlannerCustomized: isSingleStoryBeatPlannerCustomized,
  isSceneOutlineCustomized: isSingleStorySceneOutlineCustomized,
  isControlCustomized: isSingleStoryCreationControlCustomized,
  currentDraft: singleStoryCreationCurrentDraft,
  canSaveSnapshot: canSaveSingleStoryCreationSnapshot,
} = singleStoryCreationDerivedState;

const batchStoryCreationDerivedState = useMemo(
  () => (
    batchGenerateVisible || batchGenerating
      ? buildStoryCreationDerivedState({
        scope: 'batch',
        creativeMode: batchSelectedCreativeMode,
        storyFocus: batchSelectedStoryFocus,
        plotStage: batchSelectedPlotStage,
        storyCreationBriefDraft: batchStoryCreationBriefDraft,
        systemStoryCreationBrief: batchSystemStoryCreationBrief,
        projectDefaultStoryCreationBrief,
        beatPlannerDraft: batchStoryBeatPlannerDraft,
        systemBeatPlannerDraft: batchSystemStoryBeatPlanner,
        sceneOutlineDraft: batchStorySceneOutlineDraft,
        suggestedSceneOutlineDraft: batchSuggestedStorySceneOutline,
        storageKey: batchStoryCreationDraftStorageKey,
        resolveStoryCreationPromptState,
      })
      : buildStoryCreationDerivedState({
        scope: 'batch',
        creativeMode: undefined,
        storyFocus: undefined,
        plotStage: undefined,
        storyCreationBriefDraft: '',
        systemStoryCreationBrief: '',
        projectDefaultStoryCreationBrief: '',
        beatPlannerDraft: EMPTY_STORY_BEAT_PLANNER_DRAFT,
        systemBeatPlannerDraft: EMPTY_STORY_BEAT_PLANNER_DRAFT,
        sceneOutlineDraft: EMPTY_STORY_SCENE_OUTLINE_DRAFT,
        suggestedSceneOutlineDraft: EMPTY_STORY_SCENE_OUTLINE_DRAFT,
        storageKey: null,
        resolveStoryCreationPromptState,
      })
  ),
  [
    batchGenerateVisible,
    batchGenerating,
    batchSelectedCreativeMode,
    batchSelectedPlotStage,
    batchSelectedStoryFocus,
    batchStoryBeatPlannerDraft,
    batchStoryCreationBriefDraft,
    batchStoryCreationDraftStorageKey,
    batchStorySceneOutlineDraft,
    batchSuggestedStorySceneOutline,
    batchSystemStoryBeatPlanner,
    batchSystemStoryCreationBrief,
    projectDefaultStoryCreationBrief,
  ],
);

const {
  defaultBrief: batchDefaultStoryCreationBrief,
  resolvedBrief: resolvedBatchStoryCreationBrief,
  promptLayerLabels: batchStoryCreationPromptLayerLabels,
  promptCharCount: batchStoryCreationPromptCharCount,
  isPromptVerbose: isBatchStoryCreationPromptVerbose,
  isBriefCustomized: isBatchStoryCreationBriefCustomized,
  isBeatPlannerCustomized: isBatchStoryBeatPlannerCustomized,
  isSceneOutlineCustomized: isBatchStorySceneOutlineCustomized,
  isControlCustomized: isBatchStoryCreationControlCustomized,
  currentDraft: batchStoryCreationCurrentDraft,
  canSaveSnapshot: canSaveBatchStoryCreationSnapshot,
} = batchStoryCreationDerivedState;

const restoreSingleStoryCreationSession = useCallback(async ({
  isCancelled,
  setSnapshots,
}: StoryCreationRestoreContext) => {
    const chapterId = currentEditingChapter?.id ?? null;
    await restoreSingleStoryCreationPersistenceWorkflow({
      currentChapterId: currentEditingChapter?.id,
      currentChapterNumber: currentEditingChapter?.chapter_number,
      storageKey: singleStoryCreationDraftStorageKey,
      loadStoryCreationPersistence,
      resetCockpit: resetSingleStoryCreationCockpit,
      manualBriefSentinel: MANUAL_STORY_CREATION_BRIEF_SENTINEL,
      singleDefaultBrief: singleDefaultStoryCreationBrief,
      projectDefaultBrief: projectDefaultStoryCreationBrief,
      projectDefaultCreativeMode,
      projectDefaultStoryFocus,
      projectDefaultPlotStage,
      projectDefaultQualityPreset,
      projectDefaultQualityNotes,
      totalChapters: knownStructureChapterCount,
      inferPlotStage,
      isCancelled: () => (
        isCancelled()
        || !isPageActiveRef.current
        || editingChapterIdRef.current !== chapterId
      ),
      setAutoBriefRef: (value) => { singleStoryCreationAutoBriefRef.current = value; },
      setBeatPlannerAutoRef: (value) => { singleStoryBeatPlannerAutoRef.current = value; },
      setSceneOutlineAutoRef: (value) => { singleStorySceneOutlineAutoRef.current = value; },
      setTemporaryNarrativePerspective,
      setSelectedCreativeMode,
      setSelectedStoryFocus,
      setSelectedPlotStage,
      setSelectedQualityPreset,
      setSelectedQualityNotes,
      setStoryCreationBriefDraft: setSingleStoryCreationBriefDraft,
      setBeatPlannerDraft: setSingleStoryBeatPlannerDraft,
      setSceneOutlineDraft: setSingleStorySceneOutlineDraft,
      setSnapshots,
    });
  }, [
    currentEditingChapter?.chapter_number,
    currentEditingChapter?.id,
    inferPlotStage,
    knownStructureChapterCount,
    projectDefaultCreativeMode,
    projectDefaultPlotStage,
    projectDefaultQualityNotes,
    projectDefaultQualityPreset,
    projectDefaultStoryCreationBrief,
    projectDefaultStoryFocus,
    resetSingleStoryCreationCockpit,
    singleDefaultStoryCreationBrief,
    singleStoryCreationDraftStorageKey,
  ]);

  const restoreBatchStoryCreationSession = useCallback(async ({
    isCancelled,
    setSnapshots,
  }: StoryCreationRestoreContext) => {
    await restoreBatchStoryCreationPersistenceWorkflow({
      storageKey: batchStoryCreationDraftStorageKey,
      loadStoryCreationPersistence,
      resetCockpit: resetBatchStoryCreationCockpit,
      manualBriefSentinel: MANUAL_STORY_CREATION_BRIEF_SENTINEL,
      batchDefaultBrief: batchDefaultStoryCreationBrief,
      projectDefaultBrief: projectDefaultStoryCreationBrief,
      projectDefaultCreativeMode,
      projectDefaultStoryFocus,
      projectDefaultPlotStage,
      projectDefaultQualityPreset,
      projectDefaultQualityNotes,
      isCancelled: () => (
        isCancelled()
        || !isPageActiveRef.current
      ),
      setAutoBriefRef: (value) => { batchStoryCreationAutoBriefRef.current = value; },
      setBeatPlannerAutoRef: (value) => { batchStoryBeatPlannerAutoRef.current = value; },
      setSceneOutlineAutoRef: (value) => { batchStorySceneOutlineAutoRef.current = value; },
      setSelectedCreativeMode: setBatchSelectedCreativeMode,
      setSelectedStoryFocus: setBatchSelectedStoryFocus,
      setSelectedPlotStage: setBatchSelectedPlotStage,
      setSelectedQualityPreset: setBatchSelectedQualityPreset,
      setSelectedQualityNotes: setBatchSelectedQualityNotes,
      setStoryCreationBriefDraft: setBatchStoryCreationBriefDraft,
      setBeatPlannerDraft: setBatchStoryBeatPlannerDraft,
      setSceneOutlineDraft: setBatchStorySceneOutlineDraft,
      setSnapshots,
    });
  }, [
    batchDefaultStoryCreationBrief,
    batchStoryCreationDraftStorageKey,
    projectDefaultCreativeMode,
    projectDefaultPlotStage,
    projectDefaultQualityNotes,
    projectDefaultQualityPreset,
    projectDefaultStoryCreationBrief,
    projectDefaultStoryFocus,
    resetBatchStoryCreationCockpit,
  ]);

  const persistSingleStoryCreationSession = useCallback(() => {
    persistSingleStoryCreationDraftWorkflow({
      currentChapterId: currentEditingChapter?.id,
      storageKey: singleStoryCreationDraftStorageKey,
      loadStoryCreationPersistence,
      creativeMode: selectedCreativeMode,
      storyFocus: selectedStoryFocus,
      plotStage: selectedPlotStage,
      narrativePerspective: temporaryNarrativePerspective,
      storyCreationBriefDraft: singleStoryCreationBriefDraft,
      beatPlannerDraft: singleStoryBeatPlannerDraft,
      sceneOutlineDraft: singleStorySceneOutlineDraft,
      isBriefCustomized: isSingleStoryCreationBriefCustomized,
      isBeatPlannerCustomized: isSingleStoryBeatPlannerCustomized,
      isSceneOutlineCustomized: isSingleStorySceneOutlineCustomized,
    });
  }, [
    currentEditingChapter?.id,
    isSingleStoryBeatPlannerCustomized,
    isSingleStoryCreationBriefCustomized,
    isSingleStorySceneOutlineCustomized,
    selectedCreativeMode,
    selectedPlotStage,
    selectedStoryFocus,
    singleStoryBeatPlannerDraft,
    singleStoryCreationBriefDraft,
    singleStoryCreationDraftStorageKey,
    singleStorySceneOutlineDraft,
    temporaryNarrativePerspective,
  ]);

  const persistBatchStoryCreationSession = useCallback(() => {
    persistBatchStoryCreationDraftWorkflow({
      storageKey: batchStoryCreationDraftStorageKey,
      loadStoryCreationPersistence,
      creativeMode: batchSelectedCreativeMode,
      storyFocus: batchSelectedStoryFocus,
      plotStage: batchSelectedPlotStage,
      storyCreationBriefDraft: batchStoryCreationBriefDraft,
      beatPlannerDraft: batchStoryBeatPlannerDraft,
      sceneOutlineDraft: batchStorySceneOutlineDraft,
      isBriefCustomized: isBatchStoryCreationBriefCustomized,
      isBeatPlannerCustomized: isBatchStoryBeatPlannerCustomized,
      isSceneOutlineCustomized: isBatchStorySceneOutlineCustomized,
    });
  }, [
    batchSelectedCreativeMode,
    batchSelectedPlotStage,
    batchSelectedStoryFocus,
    batchStoryBeatPlannerDraft,
    batchStoryCreationBriefDraft,
    batchStoryCreationDraftStorageKey,
    batchStorySceneOutlineDraft,
    isBatchStoryBeatPlannerCustomized,
    isBatchStoryCreationBriefCustomized,
    isBatchStorySceneOutlineCustomized,
  ]);

  const {
    snapshots: singleStoryCreationSnapshots,
    setSnapshots: setSingleStoryCreationSnapshots,
  } = useStoryCreationPersistenceSession({
    active: isEditorOpen,
    sessionKey: singleStoryCreationDraftStorageKey,
    restoreDraft: restoreSingleStoryCreationSession,
    persistDraft: persistSingleStoryCreationSession,
  });

  const {
    snapshots: batchStoryCreationSnapshots,
    setSnapshots: setBatchStoryCreationSnapshots,
  } = useStoryCreationPersistenceSession({
    active: batchGenerateVisible || batchGenerating,
    sessionKey: batchStoryCreationDraftStorageKey,
    restoreDraft: restoreBatchStoryCreationSession,
    persistDraft: persistBatchStoryCreationSession,
  });

  const saveSingleStoryCreationSnapshot = useCallback(async (
  reason: StoryCreationSnapshotReason = 'manual',
  options?: { silent?: boolean; label?: string },
): Promise<StoryCreationSnapshot | null> => saveSingleStoryCreationSnapshotWorkflow({
  reason,
  options,
  storageKey: singleStoryCreationDraftStorageKey,
  currentDraft: singleStoryCreationCurrentDraft,
  currentSnapshots: singleStoryCreationSnapshots,
  briefDraft: singleStoryCreationBriefDraft,
  defaultBrief: singleDefaultStoryCreationBrief,
  beatPlannerDraft: singleStoryBeatPlannerDraft,
  sceneOutlineDraft: singleStorySceneOutlineDraft,
  resolveStoryCreationPromptState,
  loadStoryCreationPersistence,
  setSnapshots: setSingleStoryCreationSnapshots,
  chapterNumber: currentEditingChapter?.chapter_number,
}), [
  currentEditingChapter?.chapter_number,
  singleStoryCreationBriefDraft,
  singleStoryCreationCurrentDraft,
  singleDefaultStoryCreationBrief,
  singleStoryBeatPlannerDraft,
  singleStoryCreationDraftStorageKey,
  singleStoryCreationSnapshots,
  singleStorySceneOutlineDraft,
  setSingleStoryCreationSnapshots,
]);

const saveBatchStoryCreationSnapshot = useCallback(async (
  reason: StoryCreationSnapshotReason = 'manual',
  options?: { silent?: boolean; label?: string },
): Promise<StoryCreationSnapshot | null> => saveBatchStoryCreationSnapshotWorkflow({
  reason,
  options,
  storageKey: batchStoryCreationDraftStorageKey,
  currentDraft: batchStoryCreationCurrentDraft,
  currentSnapshots: batchStoryCreationSnapshots,
  briefDraft: batchStoryCreationBriefDraft,
  defaultBrief: batchDefaultStoryCreationBrief,
  beatPlannerDraft: batchStoryBeatPlannerDraft,
  sceneOutlineDraft: batchStorySceneOutlineDraft,
  resolveStoryCreationPromptState,
  loadStoryCreationPersistence,
  setSnapshots: setBatchStoryCreationSnapshots,
}), [
  batchDefaultStoryCreationBrief,
  batchStoryBeatPlannerDraft,
  batchStoryCreationBriefDraft,
  batchStoryCreationCurrentDraft,
  batchStoryCreationDraftStorageKey,
  batchStoryCreationSnapshots,
  batchStorySceneOutlineDraft,
  setBatchStoryCreationSnapshots,
]);

const applySingleStoryCreationSnapshot = useCallback((snapshot: StoryCreationSnapshot) => {
  applySingleStoryCreationSnapshotWorkflow({
    snapshot,
    manualBriefSentinel: MANUAL_STORY_CREATION_BRIEF_SENTINEL,
    setAutoBriefRef: (value) => { singleStoryCreationAutoBriefRef.current = value; },
    setBeatPlannerAutoRef: (value) => { singleStoryBeatPlannerAutoRef.current = value; },
    setSceneOutlineAutoRef: (value) => { singleStorySceneOutlineAutoRef.current = value; },
    setTemporaryNarrativePerspective,
    setSelectedCreativeMode,
    setSelectedStoryFocus,
    setSelectedPlotStage,
    setStoryCreationBriefDraft: setSingleStoryCreationBriefDraft,
    setBeatPlannerDraft: setSingleStoryBeatPlannerDraft,
    setSceneOutlineDraft: setSingleStorySceneOutlineDraft,
    inferPlotStage,
    chapterNumber: currentEditingChapter?.chapter_number,
    totalChapters: knownStructureChapterCount,
  });
}, [currentEditingChapter?.chapter_number, inferPlotStage, knownStructureChapterCount]);

const applyBatchStoryCreationSnapshot = useCallback((snapshot: StoryCreationSnapshot) => {
  applyBatchStoryCreationSnapshotWorkflow({
    snapshot,
    manualBriefSentinel: MANUAL_STORY_CREATION_BRIEF_SENTINEL,
    setAutoBriefRef: (value) => { batchStoryCreationAutoBriefRef.current = value; },
    setBeatPlannerAutoRef: (value) => { batchStoryBeatPlannerAutoRef.current = value; },
    setSceneOutlineAutoRef: (value) => { batchStorySceneOutlineAutoRef.current = value; },
    setSelectedCreativeMode: setBatchSelectedCreativeMode,
    setSelectedStoryFocus: setBatchSelectedStoryFocus,
    setSelectedPlotStage: setBatchSelectedPlotStage,
    setStoryCreationBriefDraft: setBatchStoryCreationBriefDraft,
    setBeatPlannerDraft: setBatchStoryBeatPlannerDraft,
    setSceneOutlineDraft: setBatchStorySceneOutlineDraft,
  });
}, []);

const deleteSingleStoryCreationSnapshot = useCallback(async (snapshotId: string) => (
  deleteSingleStoryCreationSnapshotWorkflow({
    storageKey: singleStoryCreationDraftStorageKey,
    snapshotId,
    loadStoryCreationPersistence,
    setSnapshots: setSingleStoryCreationSnapshots,
  })
), [setSingleStoryCreationSnapshots, singleStoryCreationDraftStorageKey]);

const deleteBatchStoryCreationSnapshot = useCallback(async (snapshotId: string) => (
  deleteBatchStoryCreationSnapshotWorkflow({
    storageKey: batchStoryCreationDraftStorageKey,
    snapshotId,
    loadStoryCreationPersistence,
    setSnapshots: setBatchStoryCreationSnapshots,
  })
), [batchStoryCreationDraftStorageKey, setBatchStoryCreationSnapshots]);
  useEffect(() => {
    syncStoryCreationAutoDrafts({
      defaultBrief: singleDefaultStoryCreationBrief,
      previousAutoBrief: singleStoryCreationAutoBriefRef.current,
      setAutoBriefRef: (value) => { singleStoryCreationAutoBriefRef.current = value; },
      systemPlanner: singleSystemStoryBeatPlanner,
      previousAutoPlanner: singleStoryBeatPlannerAutoRef.current,
      setAutoPlannerRef: (value) => { singleStoryBeatPlannerAutoRef.current = value; },
      suggestedOutline: singleSuggestedStorySceneOutline,
      previousSuggestedOutline: singleStorySceneOutlineAutoRef.current,
      setAutoSceneOutlineRef: (value) => { singleStorySceneOutlineAutoRef.current = value; },
      setBriefDraft: setSingleStoryCreationBriefDraft,
      setPlannerDraft: setSingleStoryBeatPlannerDraft,
      setSceneOutlineDraft: setSingleStorySceneOutlineDraft,
    });
  }, [singleDefaultStoryCreationBrief, singleSuggestedStorySceneOutline, singleSystemStoryBeatPlanner]);

  useEffect(() => {
    syncStoryCreationAutoDrafts({
      defaultBrief: batchDefaultStoryCreationBrief,
      previousAutoBrief: batchStoryCreationAutoBriefRef.current,
      setAutoBriefRef: (value) => { batchStoryCreationAutoBriefRef.current = value; },
      systemPlanner: batchSystemStoryBeatPlanner,
      previousAutoPlanner: batchStoryBeatPlannerAutoRef.current,
      setAutoPlannerRef: (value) => { batchStoryBeatPlannerAutoRef.current = value; },
      suggestedOutline: batchSuggestedStorySceneOutline,
      previousSuggestedOutline: batchStorySceneOutlineAutoRef.current,
      setAutoSceneOutlineRef: (value) => { batchStorySceneOutlineAutoRef.current = value; },
      setBriefDraft: setBatchStoryCreationBriefDraft,
      setPlannerDraft: setBatchStoryBeatPlannerDraft,
      setSceneOutlineDraft: setBatchStorySceneOutlineDraft,
    });
  }, [batchDefaultStoryCreationBrief, batchSuggestedStorySceneOutline, batchSystemStoryBeatPlanner]);

  const singleStoryPresetRequestIdRef = useRef(0);
  const batchStoryPresetRequestIdRef = useRef(0);
  useEffect(() => {

    const handleResize = () => {

      setIsMobile(window.innerWidth <= 768);

    };



    window.addEventListener('resize', handleResize);

    return () => window.removeEventListener('resize', handleResize);

  }, []);



  useEffect(() => {

    editingChapterIdRef.current = editingId;

  }, [editingId]);



  useEffect(() => {

    isEditorOpenRef.current = isEditorOpen;

  }, [isEditorOpen]);

  const { refreshChapters } = useChapterQueries();
  const { updateChapter, deleteChapter } = useChapterCommands();
  const { generateChapterContentStream } = useChapterGenerationWorkflow({
    refreshChapters,
  });

  const {
    activateAnalysisProject,
    getAnalysisTasksSnapshot,
    loadAnalysisTasks,
    refreshChapterAnalysisTask,
    startPollingTask,
    stopAnalysisPolling,
    updateAnalysisTasksMap,
  } = useChapterAnalysisTaskCoordinator({
    chapters,
    currentProjectId,
    currentProjectIdRef,
    isPageActiveRef,
  });

  useEffect(() => {
    isPageActiveRef.current = true;

    return () => {
      isPageActiveRef.current = false;
    };
  }, []);

  const reloadCurrentProject = useCallback(async () => {
    await reloadChapterProjectWorkflow({
      projectId: currentProjectId ?? undefined,
      isPageActiveRef,
      currentProjectIdRef,
      setCurrentProject,
    });
  }, [currentProjectId, setCurrentProject]);

  const refreshChapterProjectData = useCallback(async (): Promise<void> => {
    if (!currentProjectId) {
      return;
    }
    const projectId = currentProjectId;

    while (true) {
      const existing = projectDataRefreshFlightRef.current;
      if (existing) {
        if (existing.projectId === projectId) {
          return existing.promise;
        }
        try {
          await existing.promise;
        } catch {
          // A different project still needs its own refresh after the old request fails.
        }
        continue;
      }

      const refresh = refreshChapterProjectPageData(projectId, {
        refreshChapters: async (refreshProjectId) => refreshChapters(
          refreshProjectId,
          { throwOnError: true },
        ),
        refreshProject: async (refreshProjectId) => reloadChapterProjectWorkflow({
          projectId: refreshProjectId,
          isPageActiveRef,
          currentProjectIdRef,
          setCurrentProject,
        }),
        refreshAnalysis: async (latestChapters) => {
          if (!isPageActiveRef.current || currentProjectIdRef.current !== projectId) {
            return;
          }
          await loadAnalysisTasks(latestChapters);
        },
      });
      const managedRefresh = refresh.finally(() => {
        if (projectDataRefreshFlightRef.current?.promise === managedRefresh) {
          projectDataRefreshFlightRef.current = null;
        }
      });
      projectDataRefreshFlightRef.current = { projectId, promise: managedRefresh };
      return managedRefresh;
    }
  }, [currentProjectId, loadAnalysisTasks, refreshChapters, setCurrentProject]);

  const requestChapterProjectDataRefresh = useCallback(() => {
    void refreshChapterProjectData().catch((error) => {
      if (isPageActiveRef.current) {
        console.error('刷新共享章节与项目数据失败:', error);
      }
    });
  }, [refreshChapterProjectData]);

  useEffect(() => {
    initializeChapterProjectWorkflow({
      projectId: currentProjectId,
      activateAnalysisProject,
      refreshProjectData: requestChapterProjectDataRefresh,
      loadWritingStyles,
      checkAndRestoreBatchTask,
    });

    return () => {
      stopAnalysisPolling();
    };

    // Project-scoped initialization must run only when the active project changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentProjectId]);

  useEffect(() => {
    const refreshWhenActive = () => {
      if (document.visibilityState === 'visible') {
        requestChapterProjectDataRefresh();
      }
    };

    window.addEventListener('focus', refreshWhenActive);
    document.addEventListener('visibilitychange', refreshWhenActive);
    return () => {
      window.removeEventListener('focus', refreshWhenActive);
      document.removeEventListener('visibilitychange', refreshWhenActive);
    };
  }, [requestChapterProjectDataRefresh]);

  const handleCloseAnalysis = useCallback(() => {
    closeAnalysisWorkflow({
      analysisChapterId,
      projectId: currentProjectId ?? undefined,
      isPageActiveRef,
      currentProjectIdRef,
      setAnalysisVisible,
      refreshChapterAnalysisTask,
      setAnalysisChapterId,
    });
  }, [
    analysisChapterId,
    currentProjectId,
    refreshChapterAnalysisTask,
  ]);

  useEffect(() => {
    setAnalysisVisible(false);
    setAnalysisChapterId(null);
  }, [location.pathname]);
  const triggerDeferredBatchAnalysis = async (

    startChapterNumber: number,

    count: number,

    latestChapters: Chapter[]

  ) => {

    if (!currentProjectId || count <= 0) return;

    await queueDeferredBatchAnalysis({
      projectId: currentProjectId,
      startChapterNumber,
      count,
      latestChapters,
      analysisTasksMap: getAnalysisTasksSnapshot(),
      startPollingTask,
      loadAnalysisTasks,
    });

  };



  const loadWritingStyles = async () => {

    if (!currentProjectId) return;
    const projectId = currentProjectId;

    await loadChapterWritingStyles({
      projectId,
      setWritingStyles,
      setSelectedStyleId,
      normalizeWritingStyleOptions,
      areWritingStylesEqual,
      isOwnerActive: () => (
        isPageActiveRef.current
        && currentProjectIdRef.current === projectId
      ),
    });

  };



  const loadAvailableModels = useCallback(async () => (
    loadChapterAvailableModels({
      setAvailableModels,
      setSelectedModel,
    })
  ), []);



  useChapterCompletedTaskRefreshes({
    batchGenerating,
    batchTaskId,
    currentProjectId,
    loadAnalysisTasks,
    refreshChapterAnalysisTask,
    reloadCurrentProject,
    singleGenerationOverlayLoading,
  });



  const showBrowserNotification = useMemo(createChapterBatchBrowserNotifier, []);

  // Precompute chapter ordering, grouping and generation availability before early return.

  const {
    expandedChapterGroupKeys,
    groupedChapters,
    sortedChapters,
  } = useChapterListViewModel(chapters);

  const {
    chapterGenerationStateById,
    batchStartChapterOptions,
    firstIncompleteChapter,
  } = useMemo(
    () => buildChapterGenerationAvailability(sortedChapters),
    [sortedChapters],
  );



  const sortedOutlines = useMemo(
    () => [...outlines].sort((a, b) => a.order_index - b.order_index),
    [outlines]
  );

  useEffect(() => {
    chaptersByIdRef.current = Object.fromEntries(
      chapters.map((chapter) => [chapter.id, chapter]),
    );
  }, [chapters]);



  const canGenerateChapter = (chapter: Chapter): boolean => {

    return chapterGenerationStateById[chapter.id]?.canGenerate ?? false;

  };



  const getGenerateDisabledReason = (chapter: Chapter): string => {

    return chapterGenerationStateById[chapter.id]?.disabledReason || '';

  };
  const currentEditingCanGenerate = currentEditingChapter ? canGenerateChapter(currentEditingChapter) : false;
  const currentEditingGenerateDisabledReason = currentEditingChapter ? getGenerateDisabledReason(currentEditingChapter) : "";
  const canAnalyzeCurrentChapter = Boolean(currentEditingChapter?.id && currentEditingChapter.content?.trim());

  const editingPlanEditorData = useMemo(
    () => buildChapterPlanEditorData(editingPlanChapter),
    [editingPlanChapter],
  );

  const chapterReaderModalState = useMemo(
    () => buildChapterReaderModalState({
      readerVisible,
      readingChapter,
    }),
    [readerVisible, readingChapter],
  );


  const planEditorModalState = useMemo(
    () => buildChapterPlanEditorModalState({
      planEditorVisible,
      editingPlanChapter,
      editingPlanEditorData,
      currentProjectId: currentProjectId ?? undefined,
    }),
    [currentProjectId, editingPlanChapter, editingPlanEditorData, planEditorVisible],
  );


  const handleOpenModal = useCallback((id: string) => {
    const chapter = chaptersByIdRef.current[id];
    if (!chapter) {
      return;
    }

    openChapterModalWorkflow({
      chapterId: chapter.id,
      chapters: [chapter],
      form,
      setEditingId,
      setIsModalOpen,
    });

  }, [form]);



  const handleSubmit = async (values: ChapterUpdate) => {

    await submitChapterModalWorkflow({
      editingId,
      values,
      updateChapter,
      refreshChapters,
      setIsModalOpen,
      form,
    });

  };



  const handleOpenEditor = useCallback((id: string) => {
    const chapter = chaptersByIdRef.current[id];
    if (!chapter) {
      return;
    }

    openChapterEditorWorkflow({
      chapterId: chapter.id,
      chapters: [chapter],
      editorForm,
      setCurrentChapter,
      resetSingleStoryCreationCockpit,
      setEditingId,
      setIsEditorOpen,
      setChapterQualityMetrics,
      loadAvailableModels,
    });

  }, [editorForm, loadAvailableModels, resetSingleStoryCreationCockpit, setCurrentChapter]);



  const handleEditorSubmit = async (values: ChapterUpdate) => {

    await submitChapterEditorWorkflow({
      editingId,
      currentProjectId: currentProjectId ?? undefined,
      values,
      updateChapter,
      setCurrentProject,
      setChapterQualityMetrics,
      setIsEditorOpen,
      setEditingId,
      setCurrentChapter,
    });

  };



  const handleGenerate = async () => {
    const generationRunId = singleGenerationRunRef.current + 1;
    singleGenerationRunRef.current = generationRunId;
    singleModelOutput.resetModelOutput();

    await startSingleChapterGenerationWorkflow({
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
      currentProjectId: currentProjectId ?? undefined,
      isPageActiveRef,
      editorForm,
      isEditorOpenRef,
      editingChapterIdRef,
      updateAnalysisTasksMap,
      startPollingTask,
      setRunningSingleChapterTasks,
      setChapterQualityRefreshToken,
      onModelChunk: singleModelOutput.onChunk,
      onModelReasoningChunk: singleModelOutput.onReasoningChunk,
      isGenerationRunActive: () => singleGenerationRunRef.current === generationRunId,
    });
  };
  const showGenerateModal = async (chapter: Chapter) => {
    await openSingleChapterGenerateWorkflow({
      modal,
      chapter,
      sortedChapters,
      writingStyles,
      selectedStyleId,
      selectedCreativeMode,
      selectedStoryFocus,
      selectedPlotStage,
      targetWordCount,
      handleGenerate,
      message,
    });
  };
  const {
    registerBatchTaskMeta,
    removeBatchTaskMeta,
    restoreBatchTask: checkAndRestoreBatchTask,
    startBatchPolling,
  } = useChapterBatchGenerationSession({
    currentProjectId,
    currentProjectTitle,
    currentProjectIdRef,
    isPageActiveRef,
    loadAnalysisTasks,
    refreshChapters,
    reloadCurrentProject,
    setBatchGenerateVisible,
    setBatchGenerating,
    setBatchProgress,
    setBatchTaskId,
    showBrowserNotification,
    triggerDeferredBatchAnalysis,
  });

  const handleBatchGenerate = async (values: BatchGenerateFormValues) => {
    if (!currentProjectId) return;

    await startBatchGenerationWorkflow({
      values,
      projectId: currentProjectId,
      selectedStyleId,
      targetWordCount,
      model: batchSelectedModel,
      creativeMode: batchSelectedCreativeMode,
      storyFocus: batchSelectedStoryFocus,
      plotStage: batchSelectedPlotStage,
      qualityPreset: batchSelectedQualityPreset,
      qualityNotes: batchSelectedQualityNotes,
      qualityMetricsSummary: batchQualityMetricsSummary,
      batchStoryCreationBriefDraft,
      batchDefaultStoryCreationBrief,
      batchStoryBeatPlannerDraft,
      batchStorySceneOutlineDraft,
      knownStructureChapterCount,
      resolveStoryCreationPromptState,
      resolveCreationPresetByModes,
      saveStoryCreationSnapshot: saveBatchStoryCreationSnapshot,
      setBatchGenerating,
      setBatchGenerateVisible,
      setBatchTaskId,
      registerTaskMeta: registerBatchTaskMeta,
      setBatchProgress,
      startBatchPolling,
      showBrowserNotification,
    });
  };
  const handleCancelBatchGenerate = async () => {
    await cancelBatchGenerationWorkflow({
      batchTaskId,
      projectId: currentProjectId ?? undefined,
      isPageActiveRef,
      currentProjectIdRef,
      removeTaskMeta: removeBatchTaskMeta,
      refreshChapters,
      loadAnalysisTasks,
      reloadCurrentProject,
    });
  };



  const handleOpenBatchGenerate = async () => {
    await openBatchGenerationWorkflow({
      batchGenerating,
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
      cachedWordCount: getCachedWordCount(),
      setBatchGenerateVisible,
    });
  };




  const getStatusText = (status: string) => {
    const texts: Record<string, string> = {
      draft: "Draft",
      writing: "Writing",
      completed: "Completed",
    };

    return texts[status] || status;
  };

  const handleExport = () => {
    confirmChapterExportWorkflow({
      currentProject: useStore.getState().currentProject,
      chapterCount: chapters.length,
      modal,
      message,
    });
  };

  const handleShowAnalysis = useCallback((chapterId: string) => {
    setAnalysisChapterId(chapterId);
    setAnalysisVisible(true);
  }, []);

  const showManualCreateChapterModal = async () => {
    await openManualCreateChapterWorkflow({
      modal,
      chapters,
      manualCreateForm,
      sortedOutlines,
      currentProject: useStore.getState().currentProject,
      refreshChapters,
      setCurrentProject,
      message,
      handleDeleteChapter,
      getStatusText,
    });
  };

  const handleDeleteChapter = useCallback(async (chapterId: string) => {
    await deleteChapterWithRefreshWorkflow({
      chapterId,
      deleteChapter,
      refreshChapters,
      reloadCurrentProject,
      onSuccess: () => {
        message.success("Chapter deleted.");
      },
      onError: (error) => {
        message.error("Delete chapter failed: " + (error.message || "Unknown error"));
      },
    });
  }, [deleteChapter, refreshChapters, reloadCurrentProject]);

  const showExpansionPlanModal = useCallback(async (chapter: Chapter) => {
    await openExpansionPlanPreviewWorkflow({
      modal,
      chapter,
      isMobile,
      message,
    });
  }, [isMobile, modal]);

  const handleOpenPlanEditor = useCallback((chapter: Chapter) => {
    openChapterPlanEditor({
      chapter,
      setEditingPlanChapter,
      setPlanEditorVisible,
    });
  }, []);

  const handleClosePlanEditor = useCallback(() => {
    closeChapterPlanEditor({
      setEditingPlanChapter,
      setPlanEditorVisible,
    });
  }, []);

  const handleSavePlan = async (planData: ExpansionPlanData) => {
    if (!editingPlanChapter) {
      return;
    }

    await saveChapterPlan({
      chapterId: editingPlanChapter.id,
      planData,
      refreshChapters,
      closePlanEditor: handleClosePlanEditor,
    });
  };



  const handleChapterSelect = useCallback((chapterId: string) => {
    selectChapterListItem({ chapterId });
  }, []);



  // 浮动索引面板相关绑定
  const {
    floatingIndexPanelState,
    floatingIndexPanelTriggerProps,
    handleCloseIndexPanel,
  } = useFloatingIndexPanelBindings({
    groupedChapters,
    icon: <BookOutlined />,
    isMobile,
  });


  const handleOpenReader = useCallback((chapter: Chapter) => {

    openChapterReader({
      chapter,
      setReadingChapter,
      setReaderVisible,
    });

  }, []);




  const handleReaderChapterChange = async (chapterId: string) => {

    await loadReaderChapter({
      chapterId,
      setReadingChapter,
    });

  };

  const handleCloseReader = useCallback(() => {
    closeChapterReader({
      setReadingChapter,
      setReaderVisible,
    });
  }, []);


  // 关闭编辑器


  const handleCloseEditor = useCallback(() => {
    closeChapterEditor({
      setChapterQualityMetrics,
      setIsEditorOpen,
      setEditingId,
      setCurrentChapter,
    });
  }, [setCurrentChapter]);

  const editorAiSectionProps = useMemo<ChapterEditorAiSectionSectionProps | null>(() => {
    if (!isEditorOpen) {
      return null;
    }

    return {
      currentEditingChapterNumber: currentEditingChapter?.chapter_number ?? null,
      applySingleCreationPreset,
      projectDefaultCreativeMode,
      setSelectedCreativeMode,
      projectDefaultStoryFocus,
      setSelectedStoryFocus,
      selectedPlotStage,
      setSelectedPlotStage,
      singleStoryCreationControlCard,
      isSingleStoryCreationControlCustomized,
      setSingleStoryCreationBriefDraft,
      singleSystemStoryCreationBrief,
      singleStoryCreationBriefDraft,
      isSingleStoryCreationBriefCustomized,
      singleStoryBeatPlannerDraft,
      setSingleStoryBeatPlannerDraft,
      singleSystemStoryBeatPlanner,
      isSingleStoryBeatPlannerCustomized,
      isSingleStorySceneOutlineCustomized,
      setSingleStorySceneOutlineDraft,
      singleSuggestedStorySceneOutline,
      singleStorySceneOutlineDraft,
      resolvedSingleStoryCreationBrief,
      singleStoryCreationPromptLayerLabels,
      singleStoryCreationPromptCharCount,
      isSingleStoryCreationPromptVerbose,
      STORY_CREATION_PROMPT_WARN_THRESHOLD,
      copyStoryCreationPrompt,
      singleStoryCreationSnapshots,
      singleStoryCreationCurrentDraft,
      canSaveSingleStoryCreationSnapshot,
      saveSingleStoryCreationSnapshot,
      applySingleStoryCreationSnapshot,
      deleteSingleStoryCreationSnapshot,
      singleStoryAcceptanceCard,
      singleStoryCharacterArcCard,
      singleStoryExecutionChecklist,
      singleStoryObjectiveCard,
      singleStoryRepairTargetCard,
      singleStoryRepetitionRiskCard,
      singleStoryResultCard,
      isMobile,
      targetWordCount,
      CREATIVE_MODE_OPTIONS,
      selectedCreativeMode,
      STORY_FOCUS_OPTIONS,
      selectedStoryFocus,
      availableModels,
      selectedModel,
      setSelectedModel,
      setTargetWordCount,
      currentEditingChapterId: currentEditingChapter?.id ?? null,
      chapterQualityRefreshToken,
      onChapterQualityMetricsChange: setChapterQualityMetrics,
      knownStructureChapterCount,
    };
  }, [
    applySingleCreationPreset,
    applySingleStoryCreationSnapshot,
    availableModels,
    canSaveSingleStoryCreationSnapshot,
    chapterQualityRefreshToken,
    currentEditingChapter?.chapter_number,
    currentEditingChapter?.id,
    deleteSingleStoryCreationSnapshot,
    isEditorOpen,
    isMobile,
    isSingleStoryBeatPlannerCustomized,
    isSingleStoryCreationBriefCustomized,
    isSingleStoryCreationControlCustomized,
    isSingleStoryCreationPromptVerbose,
    isSingleStorySceneOutlineCustomized,
    knownStructureChapterCount,
    projectDefaultCreativeMode,
    projectDefaultStoryFocus,
    resolvedSingleStoryCreationBrief,
    saveSingleStoryCreationSnapshot,
    selectedCreativeMode,
    selectedModel,
    selectedPlotStage,
    selectedStoryFocus,
    setSelectedCreativeMode,
    setSelectedModel,
    setSelectedPlotStage,
    setSelectedStoryFocus,
    setSingleStoryBeatPlannerDraft,
    setSingleStoryCreationBriefDraft,
    setSingleStorySceneOutlineDraft,
    setTargetWordCount,
    singleStoryAcceptanceCard,
    singleStoryBeatPlannerDraft,
    singleStoryCharacterArcCard,
    singleStoryCreationBriefDraft,
    singleStoryCreationControlCard,
    singleStoryCreationCurrentDraft,
    singleStoryCreationPromptCharCount,
    singleStoryCreationPromptLayerLabels,
    singleStoryCreationSnapshots,
    singleStoryExecutionChecklist,
    singleStoryObjectiveCard,
    singleStoryRepairTargetCard,
    singleStoryRepetitionRiskCard,
    singleStoryResultCard,
    singleStorySceneOutlineDraft,
    singleSuggestedStorySceneOutline,
    singleSystemStoryBeatPlanner,
    singleSystemStoryCreationBrief,
    targetWordCount,
  ]);

  const editorModalContentProps: ChapterEditorModalContentData | null = isEditorOpen && editorAiSectionProps
    ? {
      editorForm,
      handleEditorSubmit,
      isMobile,
      currentEditingChapter,
      currentEditingCanGenerate,
      currentEditingGenerateDisabledReason,
      showGenerateModal,
      isContinuing,
      canAnalyzeCurrentChapter,
      handleShowAnalysis,
      selectedStyleId,
      setSelectedStyleId,
      writingStyles,
      currentProjectNarrativePerspective: currentProjectNarrativePerspective || undefined,
      temporaryNarrativePerspective,
      setTemporaryNarrativePerspective,
      selectedPlotStage,
      setSelectedPlotStage,
      applyInferredSinglePlotStage,
      aiSectionProps: editorAiSectionProps,
      onCloseEditor: handleCloseEditor,
    }
    : null;

  const batchGenerateModalProps: ChapterBatchGenerateModalProps | null = (
    batchGenerateVisible || batchGenerating
  )
    ? {
      applyBatchCreationPreset,
      applyBatchStoryCreationSnapshot,
      applyInferredBatchPlotStage,
      availableModels,
      batchEnableAnalysis,
      batchForm,
      batchGenerateVisible,
      batchGenerating,
      batchSelectedCreativeMode,
      batchSelectedModel,
      batchSelectedPlotStage,
      batchSelectedQualityNotes,
      batchSelectedQualityPreset,
      batchSelectedStoryFocus,
      batchStartChapterOptions,
      batchStoryBeatPlannerDraft,
      batchStoryCreationBriefDraft,
      batchStoryCreationCurrentDraft,
      batchStoryCreationSnapshots,
      batchStorySceneOutlineDraft,
      batchSuggestedStorySceneOutline,
      batchSystemStoryBeatPlanner,
      canSaveBatchStoryCreationSnapshot,
      copyStoryCreationPrompt,
      CREATIVE_MODE_OPTIONS,
      deleteBatchStoryCreationSnapshot,
      handleBatchGenerate,
      handleCancelBatchGenerate,
      isBatchStoryBeatPlannerCustomized,
      isBatchStoryCreationBriefCustomized,
      isBatchStoryCreationControlCustomized,
      isBatchStorySceneOutlineCustomized,
      isMobile,
      modal,
      knownStructureChapterCount,
      projectDefaultCreativeMode,
      projectDefaultPlotStage,
      projectDefaultQualityNotes,
      projectDefaultQualityPreset,
      projectDefaultStoryFocus,
      resolvedBatchStoryCreationBrief,
      batchStoryCreationPromptLayerLabels,
      batchStoryCreationPromptCharCount,
      isBatchStoryCreationPromptVerbose,
      STORY_CREATION_PROMPT_WARN_THRESHOLD,
      saveBatchStoryCreationSnapshot,
      selectedModel,
      selectedStyleId,
      setBatchGenerateVisible,
      setBatchSelectedCreativeMode,
      setBatchSelectedModel,
      setBatchSelectedPlotStage,
      setBatchSelectedQualityNotes,
      setBatchSelectedQualityPreset,
      setBatchSelectedStoryFocus,
      setBatchStoryBeatPlannerDraft,
      setBatchStoryCreationBriefDraft,
      setBatchStorySceneOutlineDraft,
      sortedChapters,
      STORY_FOCUS_OPTIONS,
      writingStyles,
    }
    : null;
  if (!currentProjectId || !currentProjectOutlineMode) return null;

  const heroBackground = `linear-gradient(135deg,
    color-mix(in srgb, ${token.colorPrimary} 74%, #6f4638 26%) 0%,
    color-mix(in srgb, ${token.colorInfo} 26%, #18242d 74%) 100%)`;
  const editorialInk = '#fff9f0';
  const panelBackground = `linear-gradient(180deg,
    color-mix(in srgb, ${token.colorBgContainer} 95%, white 5%) 0%,
    color-mix(in srgb, ${token.colorFillAlter} 44%, ${token.colorBgContainer} 56%) 100%)`;
  const panelBorder = `1px solid color-mix(in srgb, ${token.colorBorderSecondary} 88%, white 12%)`;
  const groupOrOutlineCount = currentProjectOutlineMode === 'one-to-many' ? groupedChapters.length : sortedChapters.length;
  const canGenerateCount = Object.values(chapterGenerationStateById).filter(
    (item) => item?.canGenerate === true,
  ).length;
  const chapterSummaryItems: Array<{ label: string; value: number | string; accent: string; compact?: boolean }> = [
    { label: '章节总数', value: sortedChapters.length, accent: editorialInk },
    { label: currentProjectOutlineMode === 'one-to-many' ? '大纲分组' : '章节序列', value: groupOrOutlineCount, accent: token.colorSuccess },
    { label: '可生成项', value: canGenerateCount, accent: token.colorInfo },
    { label: '当前模式', value: currentProjectOutlineMode === 'one-to-one' ? '一纲一章' : '一纲多章', accent: editorialInk, compact: true },
  ];

  return (
    <>
    <div style={{ display: 'flex', flexDirection: 'column', minHeight: '100%', gap: 16, overflow: 'visible', paddingBottom: 24 }}>

      {contextHolder}

      <Card
        variant="borderless"
        style={{
          background: heroBackground,
          borderRadius: 28,
          border: `1px solid color-mix(in srgb, ${token.colorBgContainer} 12%, transparent)`,
          boxShadow: `0 26px 52px color-mix(in srgb, ${token.colorText} 20%, transparent)`,
          overflow: 'hidden',
          position: 'relative',
          flexShrink: 0,
        }}
        styles={{ body: { padding: isMobile ? 20 : 24 } }}
      >
        <div style={{ position: 'absolute', top: -56, right: -28, width: 170, height: 170, borderRadius: '50%', background: 'rgba(255,255,255,0.08)', pointerEvents: 'none' }} />
        <div style={{ position: 'absolute', bottom: -30, left: isMobile ? '56%' : '28%', width: 120, height: 120, borderRadius: '50%', background: 'rgba(255,255,255,0.05)', pointerEvents: 'none' }} />
        <Row gutter={[24, 18]} align="middle" style={{ position: 'relative', zIndex: 1 }}>
          <Col xs={24} lg={14}>
            <Space direction="vertical" size={8} style={{ width: '100%' }}>
              <Text style={{ color: 'rgba(255,255,255,0.72)', fontSize: 11, letterSpacing: '0.18em', textTransform: 'uppercase' }}>
                Chapter Workspace
              </Text>
              <Title level={2} style={{ margin: 0, color: editorialInk, fontFamily: designDisplayFont, letterSpacing: '-0.03em' }}>
                章节管理
              </Title>
              <Paragraph style={{ margin: 0, color: 'rgba(255,255,255,0.82)', fontSize: 15, lineHeight: 1.8 }}>
                管理章节列表、批量生成、阅读、分析与导出入口。
              </Paragraph>
              <Space wrap size={[10, 10]}>
                <Tag style={{ borderRadius: 999, paddingInline: 12, border: '1px solid rgba(255,255,255,0.12)', background: 'rgba(255,255,255,0.08)', color: editorialInk }}>
                  {currentProjectTitle || '当前项目'}
                </Tag>
                <Tag style={{ borderRadius: 999, paddingInline: 12, border: '1px solid rgba(255,255,255,0.12)', background: 'rgba(255,255,255,0.08)', color: editorialInk }}>
                  {currentProjectOutlineMode === 'one-to-one' ? 'One outline per chapter' : 'Grouped outline mode'}
                </Tag>
              </Space>
            </Space>
          </Col>
          <Col xs={24} lg={10}>
            <Row gutter={[12, 12]}>
              {chapterSummaryItems.map((item) => (
                <Col xs={12} key={item.label}>
                  <div
                    style={{
                      minHeight: 92,
                      borderRadius: 18,
                      padding: '12px 14px',
                      background: 'rgba(255,255,255,0.08)',
                      border: '1px solid rgba(255,255,255,0.1)',
                      backdropFilter: 'blur(10px)',
                      display: 'flex',
                      flexDirection: 'column',
                      justifyContent: 'space-between',
                    }}
                  >
                    <Text style={{ color: 'rgba(255,255,255,0.72)', fontSize: 12, display: 'block' }}>{item.label}</Text>
                    <Text style={{ color: item.accent, fontWeight: 700, fontSize: item.compact ? 15 : 24, lineHeight: 1.2, wordBreak: 'break-word' }}>
                      {item.value}
                    </Text>
                  </div>
                </Col>
              ))}
            </Row>
          </Col>
        </Row>

      </Card>

      <Card
        variant="borderless"
        style={{
          borderRadius: 20,
          background: token.colorBgContainer,
          border: `1px solid ${token.colorBorderSecondary}`,
          boxShadow: `0 14px 28px color-mix(in srgb, ${token.colorText} 6%, transparent)`,
          flexShrink: 0,
        }}
        styles={{ body: { padding: isMobile ? 12 : 14 } }}
      >
        <Space wrap size={[10, 10]} style={{ width: isMobile ? '100%' : 'auto' }}>
          {currentProjectOutlineMode === 'one-to-many' && (
            <Button
              icon={<PlusOutlined />}
              onClick={showManualCreateChapterModal}
              style={{ borderRadius: 999, paddingInline: 16 }}
            >
              新建章节
            </Button>
          )}

          <Button
            type="primary"
            icon={<RocketOutlined />}
            onClick={handleOpenBatchGenerate}
            disabled={chapters.length === 0}
            style={{ borderRadius: 999, paddingInline: 16 }}
          >
            批量生成
          </Button>

          <Button
            icon={<DownloadOutlined />}
            onClick={handleExport}
            disabled={chapters.length === 0}
            style={{ borderRadius: 999, paddingInline: 16 }}
          >
            导出
          </Button>
        </Space>
      </Card>

      <Card
        variant="borderless"
        style={{
          flex: '1 0 auto',
          overflow: 'hidden',
          background: panelBackground,
          borderRadius: 24,
          border: panelBorder,
          boxShadow: `0 18px 36px color-mix(in srgb, ${token.colorText} 8%, transparent)`,
        }}
        styles={{ body: { height: '100%', padding: isMobile ? 16 : 20 } }}
      >
        <Space direction="vertical" size={16} style={{ width: '100%', height: '100%' }}>
          <div
            style={{
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: isMobile ? 'flex-start' : 'center',
              gap: 12,
              flexDirection: isMobile ? 'column' : 'row',
            }}
          >
            <Space direction="vertical" size={4}>
              <Text style={{ fontSize: 12, letterSpacing: '0.12em', textTransform: 'uppercase', color: token.colorTextTertiary }}>
                Chapter Ledger
              </Text>
              <Title level={4} style={{ margin: 0, fontFamily: designDisplayFont, color: token.colorTextBase }}>
                章节列表工作区
              </Title>
              <Paragraph style={{ margin: 0, color: token.colorTextSecondary }}>
                集中处理章节阅读、编辑、分析和计划设置。
              </Paragraph>
            </Space>
            <Tag color="blue" style={{ borderRadius: 999, paddingInline: 12 }}>
              {sortedChapters.length > 0 ? `已载入 ${sortedChapters.length} 个章节` : '尚无章节'}
            </Tag>
          </div>

          <Divider style={{ margin: 0, borderColor: token.colorBorderSecondary }} />

      <div style={{ flex: 1, overflowY: 'auto', minHeight: 0, paddingRight: isMobile ? 0 : 4 }}>
        <ChapterListSection
          sortedChapters={sortedChapters}
          outlineMode={currentProjectOutlineMode}
          groupedChapters={groupedChapters}
          expandedChapterGroupKeys={expandedChapterGroupKeys}
          isMobile={isMobile}
          chapterGenerationStateById={chapterGenerationStateById}
          onOpenReader={handleOpenReader}
          onOpenEditor={handleOpenEditor}
          onShowAnalysis={handleShowAnalysis}
          onOpenSettings={handleOpenModal}
          onDeleteChapter={handleDeleteChapter}
          onShowExpansionPlan={showExpansionPlanModal}
          onOpenPlanEditor={handleOpenPlanEditor}
        />
      </div>
        </Space>
      </Card>

      <ChapterBasicModalEntry
        open={isModalOpen}
        title={editingId ? "编辑章节" : "新建章节"}
        isMobile={isMobile}
        outlineMode={currentProjectOutlineMode}
        submitText={editingId ? "保存修改" : "创建章节"}
        form={form}
        onCancel={() => setIsModalOpen(false)}
        onFinish={handleSubmit}
      />

      {editorModalContentProps ? (
        <Modal

        title={'编辑章节内容'}

        open={isEditorOpen}

        onCancel={handleCloseEditor}

        closable

        maskClosable={false}

        keyboard

        width={isMobile ? 'calc(100vw - 32px)' : '85%'}

        centered

        style={isMobile ? {

          maxWidth: 'calc(100vw - 32px)',

          margin: '0 auto',

          padding: '0 16px'

        } : undefined}

        styles={{

          body: {

            maxHeight: isMobile ? 'calc(100dvh - 200px)' : 'calc(100dvh - 110px)',

            overflowY: 'auto',

            padding: isMobile ? '16px 12px' : '8px'

          }

        }}

        footer={null}

      >

        <Suspense
          fallback={(
            <WorkflowEntryFallback
              eyebrow="Editor Workspace"
              title="正在接管章节正文编辑工作区"
              message="系统正在恢复正文编辑、续写入口、分析链路和局部重写工具条，原有编辑状态与提交逻辑保持不变。"
              tags={[
                { label: '章节编辑', color: 'blue' },
                { label: '工作区恢复中', color: 'processing' },
                { label: '提交逻辑保持原样', color: 'green' },
              ]}
            />
          )}
        >
          <LazyChapterEditorModalContent
            contentProps={editorModalContentProps}
          />
        </Suspense>

      </Modal>
      ) : null}




      <ChapterAnalysisEntry
        chapterId={analysisChapterId}
        visible={analysisVisible}
        onClose={handleCloseAnalysis}
      />
      {batchGenerateModalProps ? (
        <ChapterBatchGenerateModalEntry
          visible={batchGenerateVisible || batchGenerating}
          modalProps={batchGenerateModalProps}
        />
      ) : null}
      <SingleChapterGenerationOverlayEntry
        modelOutput={{
          reasoningContent: singleModelOutput.reasoningContent,
          generatedContent: singleModelOutput.generatedContent,
          reasoningTruncated: singleModelOutput.reasoningTruncated,
          contentTruncated: singleModelOutput.contentTruncated,
          taskStatus: 'running',
        }}
      />
      <ChapterBatchProgressEntry
        visible={batchGenerating}
        buildCheckpointHint={buildBatchGenerationCheckpointHint}
        modelOutput={batchModelOutput}
        onCancel={() => {
          modal.confirm({
            title: '取消批量生成',
            content: '确定要停止当前批量生成任务吗？',
            okText: '停止任务',
            cancelText: '继续运行',
            okButtonProps: { danger: true },
            centered: true,
            onOk: handleCancelBatchGenerate,
          });
        }}
      />

      <FloatingIndexPanelEntry
        floatingIndexPanelState={floatingIndexPanelState}
        floatingIndexPanelTriggerProps={floatingIndexPanelTriggerProps}
        onClose={handleCloseIndexPanel}
        onChapterSelect={handleChapterSelect}
      />




      {chapterReaderModalState ? (
        <ChapterReaderEntry
          chapterReaderModalState={chapterReaderModalState}
          onClose={handleCloseReader}
          onChapterChange={handleReaderChapterChange}
        />
      ) : null}




      {planEditorModalState ? (
        <ChapterPlanEditorEntry
          planEditorModalState={planEditorModalState}
          onSave={handleSavePlan}
          onCancel={handleClosePlanEditor}
        />
      ) : null}

    </div>
    </>
  );

}
