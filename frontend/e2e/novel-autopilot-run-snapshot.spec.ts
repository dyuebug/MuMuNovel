import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  loadLatestNovelAutopilotRunSnapshot,
  loadNovelAutopilotRunSnapshot,
  loadNovelAutopilotStepsForRun,
  selectLatestNovelAutopilotRun,
} from '../src/features/novel-autopilot/runSnapshot';
import type {
  NovelAutopilotRun,
  NovelAutopilotStepListResponse,
} from '../src/features/novel-autopilot/types';

const buildRun = (
  id: string,
  status: NovelAutopilotRun['status'],
): NovelAutopilotRun => ({
  id,
  project_id: 'project-1',
  schema_version: 'novel-autopilot/v1',
  status,
  current_phase: 'chapter_loop',
  current_step: 'chapter_generate',
  current_chapter_id: 'chapter-1',
  current_chapter_number: 1,
  total_chapters: 10,
  completed_chapters: 0,
  failed_chapter_count: 0,
  pending_rewrite_count: 0,
  total_word_count: 0,
  execution_scope: 'complete_book',
  human_gate_mode: 'high_risk_only',
  gate_interval: 5,
  max_chapters: 20,
  max_tokens: 100_000,
  max_estimated_cost: null,
  max_runtime_seconds: 3_600,
  next_chapter_count: null,
  max_step_attempts: 3,
  max_consecutive_provider_failures: 5,
  max_consecutive_quality_failures: 5,
  regenerate_existing: false,
  run_book_review: true,
  run_book_polish: true,
  export_format: 'txt',
  used_tokens: 0,
  estimated_cost: 0,
  epoch: 1,
  version: 1,
  consecutive_provider_failures: 0,
  consecutive_quality_failures: 0,
  last_error_code: null,
  has_guidance: false,
  active_background_task_id: null,
  final_export_ref: null,
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:00Z',
  started_at: null,
  paused_at: null,
  completed_at: null,
  next_attempt_at: null,
});

const emptySteps = (): NovelAutopilotStepListResponse => ({ items: [] });

test.describe('novel autopilot run snapshot', () => {
  test('keeps run and step read orchestration outside the session hook', async () => {
    const [snapshotSource, sessionSource] = await Promise.all([
      readFile(new URL('../src/features/novel-autopilot/runSnapshot.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/useNovelAutopilotRunSession.ts', import.meta.url), 'utf8'),
    ]);

    expect(snapshotSource).not.toMatch(/from ['"]react['"]/);
    expect(snapshotSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(sessionSource).toContain("from './runSnapshot'");
    expect(sessionSource).not.toMatch(/novelAutopilotApi\.(?:listRuns|getRun|listSteps)\(/);
  });

  test('prefers the first active run and otherwise preserves API order', () => {
    const completed = buildRun('completed', 'completed');
    const running = buildRun('running', 'running');
    const paused = buildRun('paused', 'paused');

    expect(selectLatestNovelAutopilotRun([completed, running, paused])).toBe(running);
    expect(selectLatestNovelAutopilotRun([completed])).toBe(completed);
    expect(selectLatestNovelAutopilotRun([])).toBeNull();
  });

  test('returns an empty snapshot without requesting steps when no run exists', async () => {
    let stepRequests = 0;
    const snapshot = await loadLatestNovelAutopilotRunSnapshot({
      listRuns: async () => ({ items: [] }),
      listSteps: async () => {
        stepRequests += 1;
        return emptySteps();
      },
    }, 'project-1');

    expect(snapshot).toEqual({ run: null, steps: [], humanDecisions: [] });
    expect(stepRequests).toBe(0);
  });

  test('loads the selected run steps and normalizes missing human decisions', async () => {
    const completed = buildRun('completed', 'completed');
    const running = buildRun('running', 'running');
    const requestedRunIds: string[] = [];
    const snapshot = await loadLatestNovelAutopilotRunSnapshot({
      listRuns: async () => ({ items: [completed, running] }),
      listSteps: async (_projectId, runId) => {
        requestedRunIds.push(runId);
        return emptySteps();
      },
    }, 'project-1');

    expect(snapshot).toEqual({ run: running, steps: [], humanDecisions: [] });
    expect(requestedRunIds).toEqual(['running']);
  });

  test('starts run and step refresh reads concurrently', async () => {
    const running = buildRun('running', 'running');
    const events: string[] = [];
    let releaseRun: (() => void) | undefined;
    const runRelease = new Promise<void>((resolve) => {
      releaseRun = resolve;
    });
    const result = loadNovelAutopilotRunSnapshot({
      getRun: async () => {
        events.push('run-started');
        await runRelease;
        return { run: running };
      },
      listSteps: async () => {
        events.push('steps-started');
        releaseRun?.();
        return emptySteps();
      },
    }, 'project-1', running.id);

    await expect(result).resolves.toEqual({
      run: running,
      steps: [],
      humanDecisions: [],
    });
    expect(events).toEqual(['run-started', 'steps-started']);
  });

  test('attaches persisted steps to a newly created run without refetching the run', async () => {
    const queued = buildRun('queued', 'queued');
    const stepRequests: string[] = [];
    const snapshot = await loadNovelAutopilotStepsForRun({
      listSteps: async (projectId, runId) => {
        stepRequests.push(`${projectId}:${runId}`);
        return emptySteps();
      },
    }, 'project-1', queued);

    expect(snapshot.run).toBe(queued);
    expect(snapshot.steps).toEqual([]);
    expect(stepRequests).toEqual(['project-1:queued']);
  });
});
