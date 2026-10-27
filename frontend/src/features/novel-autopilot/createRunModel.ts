import type {
  CreateNovelAutopilotRunRequest,
  NovelAutopilotCreateRunConfig,
} from './types';

export type NovelAutopilotCreateRunFormValues = Omit<
  NovelAutopilotCreateRunConfig,
  'regenerate_existing' | 'export_format'
> & {
  total_chapters: number;
};

export const NOVEL_AUTOPILOT_CREATE_RUN_DEFAULTS: NovelAutopilotCreateRunFormValues = {
  execution_scope: 'complete_book',
  human_gate_mode: 'high_risk_only',
  gate_interval: 5,
  next_chapter_count: null,
  total_chapters: 100,
  max_chapters: 200,
  max_tokens: 4_000_000,
  max_estimated_cost: null,
  max_runtime_seconds: 604_800,
  max_step_attempts: 3,
  max_consecutive_provider_failures: 5,
  max_consecutive_quality_failures: 5,
  run_book_review: true,
  run_book_polish: true,
};

export const buildNovelAutopilotCreateRunRequest = (
  values: NovelAutopilotCreateRunFormValues,
): CreateNovelAutopilotRunRequest => ({
  total_chapters: values.total_chapters,
  config: {
    execution_scope: values.execution_scope,
    human_gate_mode: values.human_gate_mode,
    gate_interval: values.gate_interval,
    next_chapter_count: values.execution_scope === 'next_n_chapters'
      ? values.next_chapter_count
      : null,
    max_chapters: values.max_chapters,
    max_tokens: values.max_tokens,
    max_estimated_cost: values.max_estimated_cost || null,
    max_runtime_seconds: values.max_runtime_seconds,
    max_step_attempts: values.max_step_attempts,
    max_consecutive_provider_failures: values.max_consecutive_provider_failures,
    max_consecutive_quality_failures: values.max_consecutive_quality_failures,
    regenerate_existing: false,
    run_book_review: values.run_book_review,
    run_book_polish: values.run_book_polish,
    export_format: 'txt',
  },
});
