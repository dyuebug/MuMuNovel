import type {
  ActiveStoryRepairPayload,
  ChapterLatestQualityMetrics,
  ChapterQualityMetricsSummary,
  ChapterQualityProfileSummary,
} from '../../../types';
import type { ChapterBatchFailedChapter } from '../../../services/modules/chapterTaskTypes';
import { normalizeBatchGenerationCheckpoint } from './checkpoint';
import type { BatchProgressState } from './types';

export interface BatchProgressSource {
  active_story_repair_payload?: ActiveStoryRepairPayload | null;
  checkpoint?: unknown;
  completed: number;
  current_chapter_number?: number | null;
  failed_chapters?: ChapterBatchFailedChapter[] | null;
  latest_quality_metrics?: ChapterLatestQualityMetrics | null;
  quality_metrics_summary?: ChapterQualityMetricsSummary | null;
  quality_profile_summary?: ChapterQualityProfileSummary | null;
  status: string;
  total: number;
}

const clampProgressPercent = (value: number) => (
  Math.max(0, Math.min(Math.round(value), 100))
);

const readCheckpointProgress = (checkpoint: unknown): number | null => {
  if (!checkpoint || typeof checkpoint !== 'object' || Array.isArray(checkpoint)) {
    return null;
  }
  const progress = (checkpoint as { progress?: unknown }).progress;
  return typeof progress === 'number' && Number.isFinite(progress)
    ? progress
    : null;
};

export const resolveBatchProgressPercent = (source: Pick<BatchProgressSource, 'status' | 'total' | 'completed' | 'checkpoint'>): number => {
  if (source.status === 'completed') return 100;
  const checkpointProgress = readCheckpointProgress(source.checkpoint);
  if (checkpointProgress !== null) {
    return clampProgressPercent(checkpointProgress);
  }

  const total = Math.max(source.total || 0, 0);
  const completed = Math.max(source.completed || 0, 0);
  return total > 0
    ? clampProgressPercent((completed / total) * 100)
    : 0;
};

export const buildBatchProgressState = (
  source: BatchProgressSource,
): BatchProgressState => ({
  status: source.status,
  total: source.total,
  completed: source.completed,
  current_chapter_number: source.current_chapter_number ?? null,
  progress_percent: resolveBatchProgressPercent(source),
  checkpoint: normalizeBatchGenerationCheckpoint(source.checkpoint),
  latest_quality_metrics: source.latest_quality_metrics ?? undefined,
  quality_metrics_summary: source.quality_metrics_summary ?? undefined,
  quality_profile_summary: source.quality_profile_summary ?? null,
  failed_chapters: source.failed_chapters ?? [],
  active_story_repair_payload: source.active_story_repair_payload ?? null,
});
