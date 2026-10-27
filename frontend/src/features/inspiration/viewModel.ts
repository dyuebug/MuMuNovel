// 页面只编排交互；缓存、恢复与响应投影的稳定数据规则集中在此。
import type { BackgroundTaskStatus } from '../../services/modules/backgroundTasks';
import type { InspirationContext, InspirationOptionResponse, InspirationQuickGenerateResponse } from '../../services/modules/inspiration';
import { normalizeInspirationContext } from './sessionContext';

export type Step = 'idea' | 'title' | 'description' | 'theme' | 'genre' | 'perspective' | 'outline_mode' | 'confirm' | 'generating' | 'complete';
export type InspirationOptionStep = 'title' | 'description' | 'theme' | 'genre';

export type InspirationResearchAsset = {
  title: string;
  source?: string;
  summary?: string;
};

export type InspirationOptionRequest = {
  step: InspirationOptionStep;
  context: InspirationContext;
  enable_web_research?: boolean;
  web_research_query?: string;
};

export type InspirationResearchBundle = {
  query: string;
  assets: InspirationResearchAsset[];
};


export interface Message {
  type: 'ai' | 'user';
  content: string;
  options?: string[];
  isMultiSelect?: boolean;
  optionsDisabled?: boolean; // 标记选项是否已禁用
  canRefine?: boolean; // 是否可以优化（用于支持多轮对话）
  step?: Step; // 当前步骤（用于反馈）
}

export interface WizardData {
  title: string;
  description: string;
  theme: string;
  genre: string[];
  narrative_perspective: string;
  outline_mode: 'one-to-one' | 'one-to-many';
}

// 缓存数据接口
export interface CacheData {
  messages: Message[];
  currentStep: Step;
  wizardData: Partial<WizardData>;
  initialIdea: string;
  preferences?: string[];
  selectedOptions: string[];
  executionEnableWebResearch: boolean;
  executionWebResearchQuery: string;
  inspirationResearch: InspirationResearchBundle;
  lastFailedRequest: InspirationOptionRequest | null;
  timestamp: number;
}

// 缓存键
export const CACHE_KEY = 'inspiration_conversation_cache';
// 缓存有效期：24小时
export const CACHE_EXPIRY = 24 * 60 * 60 * 1000;

export const isRecord = (value: unknown): value is Record<string, unknown> => (
  Boolean(value) && typeof value === 'object' && !Array.isArray(value)
);

export const isInspirationOptionStep = (value: unknown): value is InspirationOptionStep => (
  value === 'title' || value === 'description' || value === 'theme' || value === 'genre'
);

export const toStringArray = (value: unknown): string[] => {
  if (typeof value === 'string') {
    return value
      .split(/[、,\n]/)
      .map((item) => item.trim())
      .filter(Boolean);
  }

  if (!Array.isArray(value)) {
    return [];
  }

  return value
    .map((item) => (typeof item === 'string' ? item.trim() : ''))
    .filter(Boolean);
};

export const normalizeInspirationOptionResponse = (value: unknown): InspirationOptionResponse | null => {
  if (!isRecord(value)) {
    return null;
  }

  const options = toStringArray(value.options);
  return {
    prompt: typeof value.prompt === 'string' ? value.prompt : undefined,
    options,
    error: typeof value.error === 'string' ? value.error : undefined,
    research_query: typeof value.research_query === 'string' ? value.research_query : undefined,
    research_status: value.research_status === 'used' || value.research_status === 'failed'
      || value.research_status === 'not_performed' || value.research_status === 'not_requested'
      ? value.research_status : undefined,
    session_context: normalizeInspirationContext(value.session_context),
    research_assets: Array.isArray(value.research_assets)
      ? value.research_assets
        .filter(isRecord)
        .map((asset) => ({
          title: typeof asset.title === 'string' ? asset.title : '',
          source: typeof asset.source === 'string' ? asset.source : undefined,
          summary: typeof asset.summary === 'string' ? asset.summary : undefined,
        }))
      : undefined,
  };
};

export const normalizeInspirationQuickGenerateResponse = (value: unknown): InspirationQuickGenerateResponse | null => {
  if (!isRecord(value)) {
    return null;
  }

  return {
    title: typeof value.title === 'string' ? value.title : '',
    session_context: normalizeInspirationContext(value.session_context),
    description: typeof value.description === 'string' ? value.description : '',
    theme: typeof value.theme === 'string' ? value.theme : '',
    genre: toStringArray(value.genre),
    narrative_perspective: typeof value.narrative_perspective === 'string'
      ? value.narrative_perspective
      : '',
    error: typeof value.error === 'string' ? value.error : undefined,
  };
};

export const getInspirationTaskStep = (
  task: BackgroundTaskStatus,
  fallbackRequest?: InspirationOptionRequest | null,
): InspirationOptionStep | null => {
  const checkpointStep = task.checkpoint?.inspiration_step;
  if (isInspirationOptionStep(checkpointStep)) {
    return checkpointStep;
  }

  if (isInspirationOptionStep(fallbackRequest?.step)) {
    return fallbackRequest.step;
  }

  return null;
};

export const areSameStringArray = (left?: string[], right?: string[]) => (
  JSON.stringify(left ?? []) === JSON.stringify(right ?? [])
);

export const formatInspirationPrompt = (fallbackPrompt: string, response?: InspirationOptionResponse) => {
  const prompt = response?.prompt?.trim() || fallbackPrompt;
  const query = response?.research_query?.trim();
  const assets = Array.isArray(response?.research_assets) ? response.research_assets : [];
  if (!query && assets.length === 0) {
    return prompt;
  }

  const assetTitles = assets
    .map((asset) => asset.title?.trim() || asset.source?.trim() || '')
    .filter(Boolean)
    .slice(0, 2);
  const usedResearch = response?.research_status === 'used' && assetTitles.length > 0;
  const notes = [usedResearch
    ? `已结合联网检索${query ? `：${query}` : ''}`
    : response?.research_status === 'failed'
      ? '本轮联网检索失败，未使用检索资料。'
      : '本轮未执行联网检索；检索词或缓存资料不代表已用于生成。'];
  if (query && !usedResearch) notes.push(`检索词：${query}`);
  if (assetTitles.length > 0) {
    notes.push(`${usedResearch ? '参考资料' : '缓存资料'}：${assetTitles.join(' / ')}`);
  }
  return `${prompt}\n\n${notes.join('\n')}`;
};

export const clampPreviewText = (value: string | undefined, fallback: string, maxLength = 72) => {
  const normalized = value?.trim();
  if (!normalized) {
    return fallback;
  }
  return normalized.length > maxLength
    ? `${normalized.slice(0, maxLength).trim()}...`
    : normalized;
};
