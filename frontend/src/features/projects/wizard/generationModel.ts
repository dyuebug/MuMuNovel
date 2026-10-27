// 向导输入契约与纯恢复规则；异步执行和组件状态仍由 AIProjectGenerator 管理。
import type { BackgroundTaskStatus } from '../../../services/modules/backgroundTasks';
import type { CreativeMode, PlotStage, QualityPreset, ResearchAssetSummary, StoryFocus } from '../../../types';

export interface GenerationConfig {
  title: string;
  description: string;
  theme: string;
  genre: string | string[];
  narrative_perspective: string;
  target_words: number;
  chapter_count: number;
  character_count: number;
  outline_mode?: 'one-to-one' | 'one-to-many';
  default_creative_mode?: CreativeMode;
  default_story_focus?: StoryFocus;
  default_plot_stage?: PlotStage;
  default_story_creation_brief?: string;
  default_quality_preset?: QualityPreset;
  default_quality_notes?: string;
  provider?: string;
  model?: string;
  enable_mcp?: boolean;
  enable_web_research?: boolean;
  web_research_query?: string;
  reference_research_assets?: ResearchAssetSummary[];
  world_building_research_query?: string;
  careers_research_query?: string;
  characters_research_query?: string;
  outline_research_query?: string;
}

export type GenerationStep = 'pending' | 'processing' | 'completed' | 'error';

export interface GenerationSteps {
  worldBuilding: GenerationStep;
  careers: GenerationStep;
  characters: GenerationStep;
  outline: GenerationStep;
}

export type ResearchStepKey = keyof GenerationSteps;

export interface StepResearchSummary {
  query?: string;
  assets: ResearchAssetSummary[];
}

export const WIZARD_STREAM_INACTIVITY_TIMEOUT_MS = 90000;
export const WIZARD_HEARTBEAT_SUFFIX = '（连接保持中）';

export const appendWizardHeartbeatHint = (message: string) => {
  const normalized = message.trim();
  if (!normalized) {
    return `AI 正在处理中${WIZARD_HEARTBEAT_SUFFIX}`;
  }

  if (normalized.endsWith(WIZARD_HEARTBEAT_SUFFIX)) {
    return normalized;
  }

  return `${normalized}${WIZARD_HEARTBEAT_SUFFIX}`;
};

export interface WorldBuildingResult {
  project_id: string;
  time_period: string;
  location: string;
  atmosphere: string;
  rules: string;
  research_query?: string;
  research_assets?: ResearchAssetSummary[];
}

export interface WizardResearchPayload {
  research_query?: string;
  research_assets?: ResearchAssetSummary[];
}

export interface CareerSystemResult extends WizardResearchPayload {
  project_id?: string;
  main_careers_count?: number;
  sub_careers_count?: number;
}

export interface CharactersGenerationResult extends WizardResearchPayload {
  characters?: unknown[];
}

export type OutlineGenerationResult = WizardResearchPayload

export type ResumableWizardTaskType = 'wizard_career_system' | 'wizard_characters' | 'wizard_outline';

export const RESUMABLE_WIZARD_TASK_TYPES: ResumableWizardTaskType[] = [
  'wizard_career_system',
  'wizard_characters',
  'wizard_outline',
];

export const isMissingBackgroundTask = (task?: BackgroundTaskStatus | null) => (
  !task
  || task.task_type === 'unknown'
  || task.error === 'task_missing'
  || (task.status === 'cancelled' && (task.message === '任务不存在' || task.message === 'Task not found'))
);

export const buildGenerationSignature = (config: GenerationConfig, resumeProjectId = '') => JSON.stringify({
  title: config.title,
  description: config.description,
  theme: config.theme,
  genre: Array.isArray(config.genre) ? config.genre.join('|') : config.genre,
  target_words: config.target_words,
  chapter_count: config.chapter_count,
  character_count: config.character_count,
  resumeProjectId,
});
