import type {
  ActiveStoryRepairPayload,
  ChapterLatestQualityMetrics,
  ChapterQualityMetricsSummary,
  ChapterQualityProfileSummary,
} from '../../../types';
import type { ChapterBatchFailedChapter } from '../../../services/modules/chapterTaskTypes';

export interface BatchTaskMeta {
  startChapterNumber: number;
  count: number;
  autoAnalyze: boolean;
  projectId?: string;
}

export interface BatchGenerationCheckpointCompactionDetail {
  before?: number | null;
  after?: number | null;
}

export interface BatchGenerationCheckpointLike {
  current_chapter_number?: number | null;
  candidate_index?: number | null;
  candidate_count?: number | null;
  word_count?: number | null;
  generation_path?: string | null;
  attempt_kind?: string | null;
  rerank_used?: boolean | null;
  word_budget_repair_used?: boolean | null;
  winner_candidate_index?: number | null;
  pre_compaction_total_length?: number | null;
  context_budget_limit?: number | null;
  compaction_applied?: boolean | null;
  compaction_details?: Record<string, BatchGenerationCheckpointCompactionDetail> | null;
}

export interface BatchProgressState {
  status: string;
  total: number;
  completed: number;
  current_chapter_number: number | null;
  progress_percent?: number;
  checkpoint?: BatchGenerationCheckpointLike | null;
  estimated_time_minutes?: number;
  latest_quality_metrics?: ChapterLatestQualityMetrics | null;
  quality_metrics_summary?: ChapterQualityMetricsSummary | null;
  quality_profile_summary?: ChapterQualityProfileSummary | null;
  failed_chapters?: ChapterBatchFailedChapter[];
  active_story_repair_payload?: ActiveStoryRepairPayload | null;
}
