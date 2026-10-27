import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  buildNovelAutopilotRunMetricsViewModel,
  describeNovelAutopilotRunError,
  formatNovelAutopilotRuntime,
} from '../src/features/novel-autopilot/runPresentationModel';
import type {
  NovelAutopilotRun,
  NovelAutopilotStepRun,
} from '../src/features/novel-autopilot/types';

const buildRun = (overrides: Partial<NovelAutopilotRun> = {}): NovelAutopilotRun => ({
  id: 'run-1',
  project_id: 'project-1',
  schema_version: 'novel-autopilot-run/v1',
  status: 'running',
  current_phase: 'chapter_loop',
  current_step: 'chapter_generate',
  current_chapter_id: 'chapter-2',
  current_chapter_number: 2,
  total_chapters: 12,
  completed_chapters: 2,
  failed_chapter_count: 1,
  pending_rewrite_count: 2,
  total_word_count: 12_400,
  execution_scope: 'complete_book',
  human_gate_mode: 'high_risk_only',
  gate_interval: 5,
  max_chapters: 20,
  max_tokens: 4_000_000,
  max_estimated_cost: 12.5,
  max_runtime_seconds: 604_800,
  next_chapter_count: null,
  max_step_attempts: 3,
  max_consecutive_provider_failures: 5,
  max_consecutive_quality_failures: 4,
  regenerate_existing: false,
  run_book_review: true,
  run_book_polish: true,
  export_format: 'txt',
  used_tokens: 123_456,
  estimated_cost: 1.2345,
  epoch: 4,
  version: 11,
  consecutive_provider_failures: 2,
  consecutive_quality_failures: 1,
  last_error_code: null,
  has_guidance: false,
  active_background_task_id: 'task-1',
  final_export_ref: null,
  created_at: '2026-08-01T05:34:58Z',
  updated_at: '2026-08-01T05:40:00Z',
  started_at: '2026-08-01T05:35:00Z',
  paused_at: null,
  completed_at: null,
  next_attempt_at: null,
  ...overrides,
});

const buildStep = (
  id: string,
  status: NovelAutopilotStepRun['status'],
  attempt: number,
): NovelAutopilotStepRun => ({
  id,
  run_id: 'run-1',
  step_key: `chapter:0002:${id}`,
  step_type: 'chapter_generate',
  phase: 'chapter_loop',
  chapter_id: 'chapter-2',
  chapter_number: 2,
  attempt,
  run_epoch: 4,
  status,
  background_task_id: null,
  quality_decision: null,
  error_code: null,
  candidate_id: null,
  started_at: null,
  completed_at: null,
  created_at: '2026-08-01T05:35:00Z',
  updated_at: '2026-08-01T05:35:00Z',
});

test.describe('novel autopilot run presentation model', () => {
  test('keeps run presentation modeling and rendering behind explicit ownership boundaries', async () => {
    const [modelSource, componentSource, workbenchSource] = await Promise.all([
      readFile(new URL('../src/features/novel-autopilot/runPresentationModel.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/NovelAutopilotRunOverview.tsx', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/NovelAutopilotWorkbench.tsx', import.meta.url), 'utf8'),
    ]);

    expect(modelSource).not.toMatch(/from ['"](?:react|antd|@ant-design\/icons)['"]/);
    expect(modelSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(componentSource).toContain("from './runPresentationModel'");
    expect(componentSource).not.toContain("from './NovelAutopilotWorkbench'");
    expect(workbenchSource).toContain("from './NovelAutopilotRunOverview'");
    expect(workbenchSource).not.toMatch(
      /const (?:RunMetrics|RunSummary|RUN_ERROR_MESSAGES|formatRuntime)\b|<Statistic\b|<Progress\b/,
    );
  });

  test('formats normal metrics and prefers the running step over an earlier queued step', () => {
    const metrics = buildNovelAutopilotRunMetricsViewModel(
      buildRun(),
      [buildStep('queued', 'queued', 9), buildStep('running', 'running', 2)],
      Date.parse('2026-08-01T05:40:00Z'),
    );

    expect(metrics).toMatchObject({
      chapterProgress: 17,
      completedChapters: '2',
      totalChapters: '12',
      totalWordCount: '12,400',
      usedTokens: '123,456',
      tokenLimit: '4,000,000',
      estimatedCost: '1.2345',
      costLimit: '$12.5000',
      runtime: '5分钟 0秒',
      activeStepAttempt: '2',
    });
  });

  test('clamps progress and renders invalid numeric data explicitly', () => {
    const metrics = buildNovelAutopilotRunMetricsViewModel(buildRun({
      completed_chapters: 15,
      total_chapters: 10,
      total_word_count: -1,
      used_tokens: Number.MAX_SAFE_INTEGER + 1,
      estimated_cost: Number.POSITIVE_INFINITY,
      max_estimated_cost: Number.NaN,
      failed_chapter_count: -1,
      pending_rewrite_count: -2,
      consecutive_provider_failures: -1,
      consecutive_quality_failures: -1,
      version: -1,
      epoch: -1,
    }), []);

    expect(metrics).toMatchObject({
      chapterProgress: 100,
      totalWordCount: '—',
      usedTokens: '—',
      estimatedCost: '—',
      costLimit: '—',
      failedChapterCount: '—',
      hasFailedChapters: false,
      pendingRewriteCount: '—',
      hasPendingRewrites: false,
      providerFailures: '—',
      hasProviderFailures: false,
      qualityFailures: '—',
      hasQualityFailures: false,
      version: '—',
      epoch: '—',
    });
  });

  test('handles missing, invalid, and future runtime timestamps deterministically', () => {
    const nowMs = Date.parse('2026-08-01T05:40:00Z');

    expect(formatNovelAutopilotRuntime(null, null, nowMs)).toBe('尚未开始');
    expect(formatNovelAutopilotRuntime('invalid', null, nowMs)).toBe('—');
    expect(formatNovelAutopilotRuntime('2026-08-01T05:41:00Z', null, nowMs))
      .toBe('0分钟 0秒');
    expect(formatNovelAutopilotRuntime(
      '2026-08-01T03:35:00Z',
      '2026-08-01T05:40:00Z',
      nowMs,
    )).toBe('2小时 5分钟');
  });

  test('explains known and unknown error codes without dropping diagnostics', () => {
    expect(describeNovelAutopilotRunError('novel_autopilot_cost_estimation_unavailable'))
      .toContain('当前 Provider 尚无统一计价来源');
    expect(describeNovelAutopilotRunError('future_error_code'))
      .toBe('已记录错误，请根据步骤时间线和服务日志定位原因。（错误代码：future_error_code）');
  });
});
