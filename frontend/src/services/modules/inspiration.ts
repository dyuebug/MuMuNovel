import { api } from '../core/httpClient';
import { waitForBackgroundTaskCompletion } from '../../utils/taskPolling';
import { backgroundTaskApi } from './backgroundTasks';

export type InspirationStep = 'title' | 'description' | 'theme' | 'genre';

export type InspirationContext = {
  initial_idea?: string;
  title?: string;
  description?: string;
  theme?: string;
  /** 用户明确反馈，按先后顺序；最新冲突修改优先。 */
  preferences?: string[];
  /** 当前步骤最近展示的候选，不代表用户不喜欢。 */
  recent_options?: string[];
};

export type InspirationResearchAsset = {
  title: string;
  source?: string;
  summary?: string;
};

export type InspirationOptionResponse = {
  prompt?: string;
  options: string[];
  error?: string;
  research_query?: string;
  research_assets?: InspirationResearchAsset[];
  research_status?: 'not_requested' | 'not_performed' | 'used' | 'failed';
  session_context?: InspirationContext;
};

export type InspirationQuickGenerateResponse = {
  session_context?: InspirationContext;
  title: string;
  description: string;
  theme: string;
  genre: string[];
  narrative_perspective: string;
  error?: string;
};

type GenerateOptionsPayload = {
  step: InspirationStep;
  context: InspirationContext;
  enable_web_research?: boolean;
  web_research_query?: string;
};

type RefineOptionsPayload = {
  step: InspirationStep;
  context: InspirationContext;
  feedback: string;
  previous_options?: string[];
  enable_web_research?: boolean;
  web_research_query?: string;
};

type QuickGeneratePayload = {
  context?: InspirationContext;
  title?: string;
  description?: string;
  theme?: string;
  genre?: string | string[];
  narrative_perspective?: string;
};

const isInspirationStep = (value: unknown): value is InspirationStep => (
  value === 'title' || value === 'description' || value === 'theme' || value === 'genre'
);

const buildInspirationTaskCheckpoint = (
  taskType: 'inspiration_generate_options' | 'inspiration_refine_options' | 'inspiration_quick_generate',
  payload: Record<string, unknown>,
) => {
  const checkpoint: Record<string, unknown> = {
    source: 'inspiration',
    inspiration_action: taskType.replace('inspiration_', ''),
  };

  if (isInspirationStep(payload.step)) {
    checkpoint.inspiration_step = payload.step;
  }
  if (payload.context) {
    checkpoint.inspiration_context = payload.context;
  }

  return checkpoint;
};

const runInspirationBackgroundTask = async <T>(
  taskApi: Pick<typeof backgroundTaskApi, 'createTask' | 'getTaskStatus'>,
  taskType: 'inspiration_generate_options' | 'inspiration_refine_options' | 'inspiration_quick_generate',
  payload: Record<string, unknown>,
) => {
  const createdTask = await taskApi.createTask({
    task_type: taskType,
    payload,
    checkpoint: buildInspirationTaskCheckpoint(taskType, payload),
  });

  return waitForBackgroundTaskCompletion<typeof createdTask, T>(createdTask, {
    pollTask: taskApi.getTaskStatus,
    progressMessage: '任务已创建，正在生成中',
    resolveValue: (task) => ((task.result as T) ?? ({} as T)),
  });
};

export const createInspirationApi = (
  taskApi: Pick<typeof backgroundTaskApi, 'createTask' | 'getTaskStatus'> = backgroundTaskApi,
) => ({
  generateOptions: (data: GenerateOptionsPayload) =>
    api.post<unknown, InspirationOptionResponse>('/inspiration/generate-options', data),

  generateOptionsInBackground: (data: GenerateOptionsPayload) =>
    runInspirationBackgroundTask<InspirationOptionResponse>(
      taskApi,
      'inspiration_generate_options',
      data as Record<string, unknown>,
    ),

  refineOptions: (data: RefineOptionsPayload) =>
    api.post<unknown, InspirationOptionResponse>('/inspiration/refine-options', data),

  refineOptionsInBackground: (data: RefineOptionsPayload) =>
    runInspirationBackgroundTask<InspirationOptionResponse>(
      taskApi,
      'inspiration_refine_options',
      data as Record<string, unknown>,
    ),

  quickGenerate: (data: QuickGeneratePayload) =>
    api.post<unknown, InspirationQuickGenerateResponse>('/inspiration/quick-generate', data),

  quickGenerateInBackground: (data: QuickGeneratePayload) =>
    runInspirationBackgroundTask<InspirationQuickGenerateResponse>(
      taskApi,
      'inspiration_quick_generate',
      data as Record<string, unknown>,
    ),
});

export const inspirationApi = createInspirationApi();
