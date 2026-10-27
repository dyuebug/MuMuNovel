import type {
  BatchGenerationCheckpointCompactionDetail,
  BatchGenerationCheckpointLike,
} from './types';

const isObjectRecord = (value: unknown): value is Record<string, unknown> => (
  Boolean(value) && typeof value === 'object' && !Array.isArray(value)
);

const toOptionalNumber = (value: unknown): number | null => {
  if (typeof value === 'number' && Number.isFinite(value)) return value;
  if (typeof value === 'string' && value.trim()) {
    const parsed = Number(value);
    return Number.isFinite(parsed) ? parsed : null;
  }
  return null;
};

const toOptionalBoolean = (value: unknown): boolean | null => (
  typeof value === 'boolean' ? value : null
);

const normalizeCompactionDetails = (
  value: unknown,
): Record<string, BatchGenerationCheckpointCompactionDetail> | null => {
  if (!isObjectRecord(value)) return null;

  return Object.entries(value).reduce<Record<string, BatchGenerationCheckpointCompactionDetail>>(
    (details, [key, detail]) => {
      if (isObjectRecord(detail)) {
        details[key] = {
          before: toOptionalNumber(detail.before),
          after: toOptionalNumber(detail.after),
        };
      }
      return details;
    },
    {},
  );
};

const compactionFieldLabels: Record<string, string> = {
  recent_chapters_context: 'Recent chapters context',
  chapter_careers: 'Chapter careers',
  foreshadow_reminders: 'Foreshadow reminders',
  relevant_memories: 'Relevant memories',
  chapter_characters: 'Chapter characters',
  character_arc_snapshot: 'Character arc snapshot',
  continuation_point: 'Continuation point',
  previous_chapter_summary: 'Previous chapter summary',
};

const getCompactionFieldNames = (
  checkpoint?: BatchGenerationCheckpointLike | null,
): string[] => {
  if (!checkpoint?.compaction_details) return [];
  return Object.keys(checkpoint.compaction_details)
    .map((fieldName) => compactionFieldLabels[fieldName] ?? fieldName)
    .filter(Boolean);
};

const getCompactionAfterLength = (
  checkpoint?: BatchGenerationCheckpointLike | null,
): number | null => {
  const before = checkpoint?.pre_compaction_total_length;
  if (typeof before !== 'number') return null;
  if (!checkpoint?.compaction_applied) return before;
  if (!checkpoint.compaction_details) return null;

  const saved = Object.values(checkpoint.compaction_details).reduce((total, detail) => {
    if (typeof detail.before !== 'number' || typeof detail.after !== 'number') {
      return total;
    }
    return total + Math.max(detail.before - detail.after, 0);
  }, 0);
  return Math.max(before - saved, 0);
};

const buildCompactionHint = (
  checkpoint?: BatchGenerationCheckpointLike | null,
): string => {
  if (!checkpoint?.compaction_applied) return '';

  const before = checkpoint.pre_compaction_total_length;
  const after = getCompactionAfterLength(checkpoint);
  const limit = checkpoint.context_budget_limit;
  const fieldNames = getCompactionFieldNames(checkpoint).slice(0, 3);
  const fieldLabel = fieldNames.length > 0 ? `[${fieldNames.join(' ')}]` : '';

  if (typeof before === 'number' && typeof after === 'number' && typeof limit === 'number') {
    return `Context compacted: ${before} -> ${after}/${limit}${fieldLabel}`;
  }
  if (typeof before === 'number' && typeof after === 'number') {
    return `Context compacted: ${before} -> ${after}${fieldLabel}`;
  }
  return fieldLabel ? `Context compacted fields ${fieldLabel}` : 'Context compacted fields';
};

export const normalizeBatchGenerationCheckpoint = (
  value: unknown,
): BatchGenerationCheckpointLike | null => {
  if (!isObjectRecord(value)) return null;
  return {
    current_chapter_number: toOptionalNumber(value.current_chapter_number),
    candidate_index: toOptionalNumber(value.candidate_index),
    candidate_count: toOptionalNumber(value.candidate_count),
    word_count: toOptionalNumber(value.word_count),
    generation_path: typeof value.generation_path === 'string' ? value.generation_path : null,
    attempt_kind: typeof value.attempt_kind === 'string' ? value.attempt_kind : null,
    rerank_used: toOptionalBoolean(value.rerank_used),
    word_budget_repair_used: toOptionalBoolean(value.word_budget_repair_used),
    winner_candidate_index: toOptionalNumber(value.winner_candidate_index),
    pre_compaction_total_length: toOptionalNumber(value.pre_compaction_total_length),
    context_budget_limit: toOptionalNumber(value.context_budget_limit),
    compaction_applied: toOptionalBoolean(value.compaction_applied),
    compaction_details: normalizeCompactionDetails(value.compaction_details),
  };
};

const getGenerationPathLabel = (value?: string | null): string => {
  switch (value) {
    case 'single_pass':
      return '单轮生成';
    case 'rerank_retry':
      return '重排重试';
    case 'word_budget_repair':
      return '字数修复';
    default:
      return value ?? '';
  }
};

export const buildBatchGenerationCheckpointHint = (
  checkpoint?: BatchGenerationCheckpointLike | null,
): string => {
  if (!checkpoint) return '';
  const parts: string[] = [];
  if (typeof checkpoint.candidate_index === 'number' && typeof checkpoint.candidate_count === 'number') {
    parts.push(`候选 ${checkpoint.candidate_index}/${checkpoint.candidate_count}`);
  }
  if (typeof checkpoint.word_count === 'number' && checkpoint.word_count > 0) {
    parts.push(`${checkpoint.word_count} 字`);
  }
  const generationPathLabel = getGenerationPathLabel(checkpoint.generation_path);
  if (generationPathLabel) {
    parts.push(`路径：${generationPathLabel}`);
  }
  if (typeof checkpoint.winner_candidate_index === 'number') {
    parts.push(`胜出候选：${checkpoint.winner_candidate_index}`);
  }
  const compactionHint = buildCompactionHint(checkpoint);
  if (compactionHint) {
    parts.push(compactionHint);
  }
  return parts.join(' | ');
};
