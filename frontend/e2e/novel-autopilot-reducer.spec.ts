import { expect, test } from '@playwright/test';

import {
  initialNovelAutopilotWorkbenchState,
  novelAutopilotWorkbenchReducer,
  type NovelAutopilotWorkbenchState,
} from '../src/features/novel-autopilot/reducer';
import type {
  NovelAutopilotHumanDecisionEvent,
  NovelAutopilotRun,
  NovelAutopilotStepRun,
} from '../src/features/novel-autopilot/types';

const buildRun = (version: number, id = 'run-1'): NovelAutopilotRun => ({
  id,
  project_id: 'project-1',
  schema_version: 'novel-autopilot-run/v1',
  status: 'running',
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
  max_tokens: 1_000_000,
  max_estimated_cost: null,
  max_runtime_seconds: 3600,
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
  version,
  consecutive_provider_failures: 0,
  consecutive_quality_failures: 0,
  last_error_code: null,
  has_guidance: false,
  active_background_task_id: 'task-1',
  final_export_ref: null,
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:00Z',
  started_at: '2026-08-14T00:00:00Z',
  paused_at: null,
  completed_at: null,
  next_attempt_at: null,
});

const steps: NovelAutopilotStepRun[] = [];
const humanDecisions: NovelAutopilotHumanDecisionEvent[] = [];

const busyState = (run: NovelAutopilotRun | null = null): NovelAutopilotWorkbenchState => ({
  run,
  steps: [],
  humanDecisions: [],
  loading: true,
  refreshing: true,
  mutating: true,
  error: { source: 'refresh', message: 'old error' },
  projectDataSyncError: null,
});

test.describe('novel autopilot workbench reducer', () => {
  test('starts mutations without disturbing loaded business data', () => {
    const currentRun = buildRun(3);
    const state = novelAutopilotWorkbenchReducer({
      ...initialNovelAutopilotWorkbenchState,
      run: currentRun,
      loading: false,
      error: { source: 'refresh', message: 'old error' },
    }, { type: 'mutation_started' });

    expect(state).toMatchObject({
      run: currentRun,
      loading: false,
      mutating: true,
      error: null,
    });
  });

  test('converges every busy flag after create succeeds', () => {
    const createdRun = buildRun(1, 'created-run');
    const state = novelAutopilotWorkbenchReducer(busyState(), {
      type: 'create_succeeded',
      run: createdRun,
      steps,
      humanDecisions,
    });

    expect(state).toEqual({
      run: createdRun,
      steps,
      humanDecisions,
      loading: false,
      refreshing: false,
      mutating: false,
      error: null,
      projectDataSyncError: null,
    });
  });

  test('ignores an older refresh snapshot while ending the refresh indicator', () => {
    const currentRun = buildRun(8);
    const staleRun = buildRun(7);
    const state = novelAutopilotWorkbenchReducer(busyState(currentRun), {
      type: 'refresh_succeeded',
      run: staleRun,
      steps,
      humanDecisions,
    });

    expect(state.run).toBe(currentRun);
    expect(state.loading).toBe(true);
    expect(state.refreshing).toBe(false);
    expect(state.mutating).toBe(true);
    expect(state.error).toBeNull();
  });

  test('ignores an older mutation snapshot without clearing an unrelated refresh error', () => {
    const currentRun = buildRun(8);
    const state = novelAutopilotWorkbenchReducer(busyState(currentRun), {
      type: 'mutation_succeeded',
      run: buildRun(7),
    });

    expect(state.run).toBe(currentRun);
    expect(state.refreshing).toBe(false);
    expect(state.mutating).toBe(false);
    expect(state.error).toEqual({ source: 'refresh', message: 'old error' });
  });

  test('converges failure flags and reset returns a fresh initial state', () => {
    const failed = novelAutopilotWorkbenchReducer(busyState(buildRun(3)), {
      type: 'mutation_failed',
      error: 'mutation failed',
    });
    const reset = novelAutopilotWorkbenchReducer(failed, { type: 'reset' });

    expect(failed).toMatchObject({
      mutating: false,
      error: { source: 'mutation', message: 'mutation failed' },
    });
    expect(reset).toEqual(initialNovelAutopilotWorkbenchState);
    expect(reset).not.toBe(failed);
  });

  test('keeps mutation failures across successful and failed polling reads', () => {
    const currentRun = buildRun(8);
    const mutationFailed = novelAutopilotWorkbenchReducer({
      ...initialNovelAutopilotWorkbenchState,
      run: currentRun,
      loading: false,
    }, {
      type: 'mutation_failed',
      error: 'mutation failed',
    });
    const refreshSucceeded = novelAutopilotWorkbenchReducer(mutationFailed, {
      type: 'refresh_succeeded',
      run: buildRun(8),
      steps,
      humanDecisions,
    });
    const refreshFailed = novelAutopilotWorkbenchReducer(refreshSucceeded, {
      type: 'refresh_failed',
      error: 'refresh failed',
    });

    expect(refreshSucceeded.error).toEqual({
      source: 'mutation',
      message: 'mutation failed',
    });
    expect(refreshFailed.error).toEqual({
      source: 'mutation',
      message: 'mutation failed',
    });
    expect(refreshFailed.loading).toBe(false);
  });

  test('clears only the completing operation error and supports explicit dismissal', () => {
    const currentRun = buildRun(8);
    const readFailure = novelAutopilotWorkbenchReducer({
      ...initialNovelAutopilotWorkbenchState,
      run: currentRun,
      loading: false,
    }, {
      type: 'refresh_failed',
      error: 'refresh failed',
    });
    const mutationSuccess = novelAutopilotWorkbenchReducer({
      ...readFailure,
      mutating: true,
    }, {
      type: 'mutation_succeeded',
      run: buildRun(9),
    });
    const dismissed = novelAutopilotWorkbenchReducer(mutationSuccess, {
      type: 'dismiss_error',
    });

    expect(mutationSuccess.error).toEqual({
      source: 'refresh',
      message: 'refresh failed',
    });
    expect(dismissed.error).toBeNull();
  });

  test('read success clears only an error from the same read source', () => {
    const currentRun = buildRun(8);
    const loadErrorState: NovelAutopilotWorkbenchState = {
      ...initialNovelAutopilotWorkbenchState,
      run: currentRun,
      loading: false,
      error: { source: 'load', message: 'load failed' },
    };
    const refreshSucceeded = novelAutopilotWorkbenchReducer(loadErrorState, {
      type: 'refresh_succeeded',
      run: currentRun,
      steps,
      humanDecisions,
    });
    const loadSucceeded = novelAutopilotWorkbenchReducer(loadErrorState, {
      type: 'load_succeeded',
      run: currentRun,
      steps,
      humanDecisions,
    });

    expect(refreshSucceeded.error).toEqual({
      source: 'load',
      message: 'load failed',
    });
    expect(loadSucceeded.error).toBeNull();
  });

  test('tracks project-data synchronization health independently from operation errors', () => {
    const syncFailed = novelAutopilotWorkbenchReducer({
      ...initialNovelAutopilotWorkbenchState,
      loading: false,
      error: { source: 'refresh', message: 'refresh failed' },
    }, {
      type: 'project_data_sync_failed',
      error: 'shared data delayed',
    });
    const operationErrorDismissed = novelAutopilotWorkbenchReducer(syncFailed, {
      type: 'dismiss_error',
    });
    const syncRecovered = novelAutopilotWorkbenchReducer(operationErrorDismissed, {
      type: 'project_data_sync_succeeded',
    });

    expect(syncFailed.error).toEqual({ source: 'refresh', message: 'refresh failed' });
    expect(syncFailed.projectDataSyncError).toBe('shared data delayed');
    expect(operationErrorDismissed.error).toBeNull();
    expect(operationErrorDismissed.projectDataSyncError).toBe('shared data delayed');
    expect(syncRecovered.projectDataSyncError).toBeNull();
  });
});
