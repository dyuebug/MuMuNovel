import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import { buildNovelAutopilotTimelineRows } from '../src/features/novel-autopilot/timelineModel';
import type {
  NovelAutopilotHumanDecisionEvent,
  NovelAutopilotStepRun,
} from '../src/features/novel-autopilot/types';

const buildStep = (
  id: string,
  completedAt: string | null,
  overrides: Partial<NovelAutopilotStepRun> = {},
): NovelAutopilotStepRun => ({
  id,
  run_id: 'run-1',
  step_key: `chapter:0001:${id}`,
  step_type: 'chapter_generate',
  phase: 'chapter_loop',
  chapter_id: 'chapter-1',
  chapter_number: 1,
  attempt: 1,
  run_epoch: 1,
  status: 'completed',
  background_task_id: null,
  quality_decision: 'accept',
  error_code: null,
  candidate_id: null,
  started_at: '2026-08-07T03:00:00Z',
  completed_at: completedAt,
  created_at: '2026-08-07T02:59:00Z',
  updated_at: completedAt ?? '2026-08-07T03:00:00Z',
  ...overrides,
});

const buildDecision = (
  id: string,
  sourceStepId: string | null,
  createdAt: string,
): NovelAutopilotHumanDecisionEvent => ({
  id,
  decision: 'accept',
  source_step_id: sourceStepId,
  run_version_before: 1,
  run_version_after: 2,
  run_epoch_before: 1,
  run_epoch_after: 2,
  has_guidance: false,
  created_at: createdAt,
});

test.describe('novel autopilot timeline model', () => {
  test('keeps timeline modeling and rendering behind explicit ownership boundaries', async () => {
    const [modelSource, timelineSource, workbenchSource] = await Promise.all([
      readFile(new URL('../src/features/novel-autopilot/timelineModel.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/NovelAutopilotTimeline.tsx', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/NovelAutopilotWorkbench.tsx', import.meta.url), 'utf8'),
    ]);

    expect(modelSource).not.toMatch(/from ['"](?:react|antd)['"]/);
    expect(modelSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(timelineSource).toContain("from './timelineModel'");
    expect(timelineSource).not.toContain("from './NovelAutopilotWorkbench'");
    expect(workbenchSource).toContain("from './NovelAutopilotTimeline'");
    expect(workbenchSource).not.toMatch(/\bTableProps\b|<Table\b|const StepTimeline\b/);
  });

  test('orders a source step before a human decision at the same instant', () => {
    const timestamp = '2026-08-07T03:21:22Z';
    const step = buildStep('step-review', timestamp);
    const decision = buildDecision('decision-accept', step.id, timestamp);

    const rows = buildNovelAutopilotTimelineRows([step], [decision]);

    expect(rows.map((row) => row.id)).toEqual([
      `step:${step.id}`,
      `human-decision:${decision.id}`,
    ]);
    expect(rows[1]).toMatchObject({
      kind: 'human_decision',
      sourceStep: step,
    });
  });

  test('uses the best available step timestamp and keeps valid events before invalid ones', () => {
    const createdFallback = buildStep('step-created-fallback', null, {
      started_at: null,
      created_at: '2026-08-07T03:10:00Z',
    });
    const startedFallback = buildStep('step-started-fallback', null, {
      started_at: '2026-08-07T03:20:00Z',
    });
    const invalidDecision = buildDecision('decision-invalid', null, 'unknown-time');

    const rows = buildNovelAutopilotTimelineRows(
      [startedFallback, createdFallback],
      [invalidDecision],
    );

    expect(rows.map((row) => row.id)).toEqual([
      `step:${createdFallback.id}`,
      `step:${startedFallback.id}`,
      `human-decision:${invalidDecision.id}`,
    ]);
  });

  test('keeps missing source steps explicit and does not mutate caller arrays', () => {
    const laterStep = buildStep('step-later', '2026-08-07T03:30:00Z');
    const earlierStep = buildStep('step-earlier', '2026-08-07T03:10:00Z');
    const missingSourceDecision = buildDecision(
      'decision-missing-source',
      'step-not-returned',
      '2026-08-07T03:20:00Z',
    );
    const steps = [laterStep, earlierStep];
    const decisions = [missingSourceDecision];

    const rows = buildNovelAutopilotTimelineRows(steps, decisions);

    expect(rows.map((row) => row.id)).toEqual([
      `step:${earlierStep.id}`,
      `human-decision:${missingSourceDecision.id}`,
      `step:${laterStep.id}`,
    ]);
    expect(rows[1]).toMatchObject({ kind: 'human_decision', sourceStep: null });
    expect(steps).toEqual([laterStep, earlierStep]);
    expect(decisions).toEqual([missingSourceDecision]);
  });
});
