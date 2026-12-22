import { expect, test } from '@playwright/test';

import {
  buildBatchProgressState,
  resolveBatchProgressPercent,
} from '../src/features/chapters/batch-generation/progressProjection';
import {
  buildChapterAnalysisTaskStoreUpdate,
  buildChapterTaskStoreUpdate,
  getBatchManualReviewInfo,
} from '../src/features/background-tasks/model/chapterTaskProjection';
import type { ChapterBatchFailedChapter } from '../src/services/modules/chapterTaskTypes';

test.describe('chapter batch progress projection', () => {
  test('prefers finite checkpoint progress and clamps it to the UI range', () => {
    expect(resolveBatchProgressPercent({
      status: 'running',
      total: 10,
      completed: 2,
      checkpoint: { progress: 107.6 },
    })).toBe(100);
    expect(resolveBatchProgressPercent({
      status: 'running',
      total: 10,
      completed: 2,
      checkpoint: { progress: -3 },
    })).toBe(0);
  });

  test('uses identical progress for page and task center even for stale or invalid checkpoints', () => {
    for (const [status, progress, expected] of [
      ['completed', 50, 100], ['running', NaN, 25], ['running', 37.5, 38],
    ] as const) {
      const task = { status, completed: 1, total: 4, checkpoint: { progress } };
      const center = buildChapterTaskStoreUpdate({ ...task, taskId: 'batch', taskType: 'chapters_batch_generate' });
      expect(center.progress).toBe(expected);
      expect(buildBatchProgressState(task).progress_percent).toBe(center.progress);
    }
  });

  test('falls back to terminal or completed-over-total progress', () => {
    expect(resolveBatchProgressPercent({
      status: 'completed',
      total: 0,
      completed: 0,
      checkpoint: { progress: 'invalid' },
    })).toBe(100);
    expect(resolveBatchProgressPercent({
      status: 'running',
      total: 8,
      completed: 3,
    })).toBe(38);
    expect(resolveBatchProgressPercent({
      status: 'running',
      total: -1,
      completed: 3,
    })).toBe(0);
  });

  test('projects polling and restore fields through one normalized contract', () => {
    const repairPayload = { summary: '修复剧情断点' };
    const failedChapter: ChapterBatchFailedChapter = {
      chapter_id: 'chapter-3',
      chapter_number: 3,
      title: '第三章',
      error: '质量门禁未通过',
      retry_count: 3,
      phase: 'quality_blocked',
      quality_gate_status: 'failed',
      quality_gate_decision: 'manual_review',
      quality_gate_label: '需要复核',
      quality_gate_failed_metrics: ['连贯性'],
      future_metadata: { preserved: true },
    };
    const state = buildBatchProgressState({
      status: 'running',
      total: 5,
      completed: 2,
      current_chapter_number: 3,
      checkpoint: {
        progress: 45,
        candidate_index: '2',
        rerank_used: true,
      },
      latest_quality_metrics: {
        overall_score: 82,
        source: 'analysis',
        generated_at: '2026-08-12T00:00:00Z',
      },
      quality_metrics_summary: { avg_overall_score: 80 },
      quality_profile_summary: { version: 'v2' },
      failed_chapters: [failedChapter],
      active_story_repair_payload: repairPayload,
    });

    expect(state).toMatchObject({
      status: 'running',
      total: 5,
      completed: 2,
      current_chapter_number: 3,
      progress_percent: 45,
      checkpoint: {
        candidate_index: 2,
        rerank_used: true,
      },
      latest_quality_metrics: { overall_score: 82 },
      quality_metrics_summary: { avg_overall_score: 80 },
      quality_profile_summary: { version: 'v2' },
      failed_chapters: [failedChapter],
      active_story_repair_payload: repairPayload,
    });

    expect(state.failed_chapters?.[0]?.future_metadata).toEqual({ preserved: true });
  });

  test('interprets typed failure entries without treating ordinary failures as manual review', () => {
    const ordinaryFailure: ChapterBatchFailedChapter = {
      chapter_id: 'chapter-2',
      chapter_number: 2,
      title: '第二章',
      error: 'Provider unavailable',
      retry_count: 2,
    };
    expect(getBatchManualReviewInfo([ordinaryFailure], ordinaryFailure.error)).toBeNull();

    const manualReviewFailure: ChapterBatchFailedChapter = {
      ...ordinaryFailure,
      error: '当前内容已保留，请人工确认',
      quality_gate_decision: 'manual_review',
      quality_gate_label: '需要复核',
      quality_gate_failed_metrics: ['连贯性', '', '节奏'],
    };
    expect(getBatchManualReviewInfo([manualReviewFailure], null, null, null, null, 'batch')).toEqual({
      label: '需要复核',
      message: '当前内容已保留，请人工确认',
      failedMetrics: ['连贯性', '节奏'],
    });
  });

  test('degrades invalid optional fields to stable empty values', () => {
    expect(buildBatchProgressState({
      status: 'pending',
      total: 0,
      completed: 0,
      checkpoint: [],
      failed_chapters: null,
    })).toEqual({
      status: 'pending',
      total: 0,
      completed: 0,
      current_chapter_number: null,
      progress_percent: 0,
      checkpoint: null,
      latest_quality_metrics: undefined,
      quality_metrics_summary: undefined,
      quality_profile_summary: null,
      failed_chapters: [],
      active_story_repair_payload: null,
    });
  });
});

test.describe('chapter task store update projection', () => {
  test('builds a stable chapter task update without owning the store side effect', () => {
    const now = '2026-08-13T01:02:03.000Z';
    const failedChapter: ChapterBatchFailedChapter = {
      chapter_number: 4,
      error: '当前内容已保留，请人工确认',
      quality_gate_decision: 'manual_review',
    };

    expect(buildChapterTaskStoreUpdate({
      taskType: 'chapters_batch_generate',
      taskId: 'batch-1',
      status: 'failed',
      total: 8,
      completed: 3,
      projectId: 'project-1',
      currentChapterNumber: 4,
      checkpoint: { progress: 47.6 },
      failedChapters: [failedChapter],
      reviewRequired: true,
    }, now)).toEqual({
      task_id: 'batch-1',
      task_type: 'chapters_batch_generate',
      project_id: 'project-1',
      status: 'failed',
      progress: 48,
      message: '批量生成已生成，建议优化',
      error: null,
      stage_code: undefined,
      execution_mode: undefined,
      checkpoint: { progress: 47.6 },
      failed_chapters: [failedChapter],
      active_story_repair_payload: undefined,
      terminal_reason: undefined,
      terminal_label: undefined,
      review_required: true,
      can_resume: undefined,
      created_at: now,
      updated_at: now,
      completed_at: null,
    });
  });

  test('builds analysis updates and skips absent task state', () => {
    const now = '2026-08-13T01:02:03.000Z';
    expect(buildChapterAnalysisTaskStoreUpdate({
      has_task: true,
      task_id: 'analysis-1',
      chapter_id: 'chapter-1',
      status: 'running',
      progress: 35,
    }, 'project-1', '正在同步分析', now)).toEqual({
      task_id: 'analysis-1',
      task_type: 'chapter_analysis',
      project_id: 'project-1',
      status: 'running',
      progress: 35,
      message: '正在同步分析',
      error: null,
      stage_code: 'analysis',
      execution_mode: 'interactive',
      checkpoint: { chapter_id: 'chapter-1' },
      created_at: undefined,
      updated_at: now,
      completed_at: undefined,
    });

    expect(buildChapterAnalysisTaskStoreUpdate({
      has_task: false,
      task_id: null,
      chapter_id: 'chapter-1',
      status: 'none',
      progress: 0,
    }, 'project-1', undefined, now)).toBeNull();
  });
});
