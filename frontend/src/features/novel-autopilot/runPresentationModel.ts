import type { NovelAutopilotRun, NovelAutopilotStepRun } from './types';

const RUN_ERROR_MESSAGES: Record<string, string> = {
  novel_autopilot_budget_chapters_exhausted: '章节预算已用尽，请提高最大章节预算或缩小执行范围。',
  novel_autopilot_budget_tokens_exhausted: '已观察模型输出的估算 Token 达到上限，请提高预算后继续。',
  novel_autopilot_budget_cost_exhausted: '预估成本达到上限，请调整成本预算后继续。',
  novel_autopilot_budget_runtime_exhausted: '运行时间达到上限，请提高最大运行时长后继续。',
  novel_autopilot_step_attempts_exhausted: '当前步骤尝试次数达到上限，请检查失败原因后重试或修复。',
  novel_autopilot_provider_failures_exhausted: '模型 Provider 连续失败达到上限，请检查模型配置或服务状态。',
  novel_autopilot_quality_failures_exhausted: '连续质量失败达到上限，请调整指导、质量阈值或人工修复。',
  novel_autopilot_execution_failed: '自动创作步骤执行失败，运行状态已安全收敛；请根据步骤时间线和服务日志处理后重试。',
  novel_autopilot_cost_estimation_unavailable: '当前 Provider 尚无统一计价来源，无法可靠执行成本预算；请清空成本上限或配置受支持的计价能力。',
  chapter_quality_manual_review: '候选已保存，等待人工复核。',
  chapter_generation_attempts_exhausted: '候选已保存，等待人工复核。',
  chapter_repair_manual_review: '候选已保存，等待人工复核。',
  chapter_analysis_provider_failed: '章节分析 Provider 调用失败，未生成可供人工接受的候选。',
  chapter_repair_provider_failed: '章节返修 Provider 调用失败，未生成可供人工接受的候选。',
  chapter_analysis_result_invalid: '章节分析结果无效，未生成可供人工接受的候选。',
  chapter_repair_result_invalid: '章节返修结果无效，未生成可供人工接受的候选。',
  chapter_analysis_context_invalid: '章节分析上下文无效，未生成可供人工接受的候选。',
  chapter_repair_context_invalid: '章节返修上下文无效，未生成可供人工接受的候选。',
  chapter_analysis_provider_timeout: '章节分析 Provider 超时，请稍后重试或检查上游服务。',
  chapter_repair_provider_timeout: '章节返修 Provider 超时，请稍后重试或检查上游服务。',
  chapter_analysis_provider_rate_limited: '章节分析 Provider 触发限流，请稍后重试。',
  chapter_repair_provider_rate_limited: '章节返修 Provider 触发限流，请稍后重试。',
  chapter_analysis_provider_upstream_unavailable: '章节分析上游不可用，请稍后重试或检查服务状态。',
  chapter_repair_provider_upstream_unavailable: '章节返修上游不可用，请稍后重试或检查服务状态。',
  chapter_analysis_provider_authentication_or_configuration: '章节分析 Provider 鉴权或配置异常，请检查模型与接口配置。',
  chapter_repair_provider_authentication_or_configuration: '章节返修 Provider 鉴权或配置异常，请检查模型与接口配置。',
};

const formatNumber = (value: number) => new Intl.NumberFormat('zh-CN').format(value);

const nonNegativeInteger = (value: number | null): number | null => (
  typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : null
);

const nonNegativeFinite = (value: number | null): number | null => (
  typeof value === 'number' && Number.isFinite(value) && value >= 0 ? value : null
);

const displayInteger = (value: number | null): string => {
  const normalized = nonNegativeInteger(value);
  return normalized === null ? '—' : formatNumber(normalized);
};

export interface NovelAutopilotRunMetricsViewModel {
  chapterProgress: number;
  completedChapters: string;
  totalChapters: string;
  totalWordCount: string;
  usedTokens: string;
  tokenLimit: string;
  estimatedCost: string;
  costLimit: string;
  runtime: string;
  failedChapterCount: string;
  hasFailedChapters: boolean;
  pendingRewriteCount: string;
  hasPendingRewrites: boolean;
  providerFailures: string;
  hasProviderFailures: boolean;
  providerFailureLimit: string;
  qualityFailures: string;
  hasQualityFailures: boolean;
  qualityFailureLimit: string;
  activeStepAttempt: string;
  stepAttemptLimit: string;
  version: string;
  epoch: string;
}

export const describeNovelAutopilotRunError = (errorCode: string): string => (
  `${RUN_ERROR_MESSAGES[errorCode] ?? '已记录错误，请根据步骤时间线和服务日志定位原因。'}（错误代码：${errorCode}）`
);

export const formatNovelAutopilotRuntime = (
  startedAt: string | null,
  completedAt: string | null,
  nowMs = Date.now(),
): string => {
  if (!startedAt) {
    return '尚未开始';
  }
  const startedAtMs = new Date(startedAt).getTime();
  const finishedAtMs = completedAt ? new Date(completedAt).getTime() : nowMs;
  if (!Number.isFinite(startedAtMs) || !Number.isFinite(finishedAtMs)) {
    return '—';
  }
  const seconds = Math.max(0, Math.floor((finishedAtMs - startedAtMs) / 1000));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const remainingSeconds = seconds % 60;
  return hours > 0 ? `${hours}小时 ${minutes}分钟` : `${minutes}分钟 ${remainingSeconds}秒`;
};

export const buildNovelAutopilotRunMetricsViewModel = (
  run: NovelAutopilotRun,
  steps: readonly NovelAutopilotStepRun[],
  nowMs = Date.now(),
): NovelAutopilotRunMetricsViewModel => {
  const completedChapters = nonNegativeInteger(run.completed_chapters);
  const totalChapters = nonNegativeInteger(run.total_chapters);
  const rawProgress = completedChapters !== null && totalChapters !== null && totalChapters > 0
    ? Math.round((completedChapters / totalChapters) * 100)
    : 0;
  const activeStep = steps.find((step) => step.status === 'running')
    ?? steps.find((step) => step.status === 'queued')
    ?? null;
  const estimatedCost = nonNegativeFinite(run.estimated_cost);
  const costLimit = nonNegativeFinite(run.max_estimated_cost);
  const failedChapterCount = nonNegativeInteger(run.failed_chapter_count);
  const pendingRewriteCount = nonNegativeInteger(run.pending_rewrite_count);
  const providerFailures = nonNegativeInteger(run.consecutive_provider_failures);
  const qualityFailures = nonNegativeInteger(run.consecutive_quality_failures);

  return {
    chapterProgress: Math.max(0, Math.min(100, rawProgress)),
    completedChapters: displayInteger(run.completed_chapters),
    totalChapters: displayInteger(run.total_chapters),
    totalWordCount: displayInteger(run.total_word_count),
    usedTokens: displayInteger(run.used_tokens),
    tokenLimit: run.max_tokens === null ? '无限制' : displayInteger(run.max_tokens),
    estimatedCost: estimatedCost === null ? '—' : estimatedCost.toFixed(4),
    costLimit: run.max_estimated_cost === null
      ? '无限制'
      : costLimit === null ? '—' : `$${costLimit.toFixed(4)}`,
    runtime: formatNovelAutopilotRuntime(run.started_at, run.completed_at, nowMs),
    failedChapterCount: displayInteger(run.failed_chapter_count),
    hasFailedChapters: failedChapterCount !== null && failedChapterCount > 0,
    pendingRewriteCount: displayInteger(run.pending_rewrite_count),
    hasPendingRewrites: pendingRewriteCount !== null && pendingRewriteCount > 0,
    providerFailures: displayInteger(run.consecutive_provider_failures),
    hasProviderFailures: providerFailures !== null && providerFailures > 0,
    providerFailureLimit: displayInteger(run.max_consecutive_provider_failures),
    qualityFailures: displayInteger(run.consecutive_quality_failures),
    hasQualityFailures: qualityFailures !== null && qualityFailures > 0,
    qualityFailureLimit: displayInteger(run.max_consecutive_quality_failures),
    activeStepAttempt: displayInteger(activeStep?.attempt ?? null),
    stepAttemptLimit: displayInteger(run.max_step_attempts),
    version: displayInteger(run.version),
    epoch: displayInteger(run.epoch),
  };
};
