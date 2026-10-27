import { expect, test } from '@playwright/test';

import {
  buildBatchGenerationCheckpointHint,
  normalizeBatchGenerationCheckpoint,
} from '../src/features/chapters/batch-generation/checkpoint';

test.describe('chapter batch generation checkpoint', () => {
  test('normalizes numeric strings and rejects invalid scalar values', () => {
    expect(normalizeBatchGenerationCheckpoint({
      current_chapter_number: '12',
      candidate_index: '2',
      candidate_count: Number.NaN,
      word_count: 'not-a-number',
      rerank_used: 'yes',
      compaction_applied: true,
      compaction_details: {
        recent_chapters_context: { before: '800', after: 300 },
        invalid: 'ignored',
      },
    })).toEqual({
      current_chapter_number: 12,
      candidate_index: 2,
      candidate_count: null,
      word_count: null,
      generation_path: null,
      attempt_kind: null,
      rerank_used: null,
      word_budget_repair_used: null,
      winner_candidate_index: null,
      pre_compaction_total_length: null,
      context_budget_limit: null,
      compaction_applied: true,
      compaction_details: {
        recent_chapters_context: { before: 800, after: 300 },
      },
    });
    expect(normalizeBatchGenerationCheckpoint(null)).toBeNull();
    expect(normalizeBatchGenerationCheckpoint([])).toBeNull();
  });

  test('builds a stable hint for candidate, path, winner, and compaction data', () => {
    expect(buildBatchGenerationCheckpointHint({
      candidate_index: 2,
      candidate_count: 3,
      word_count: 2468,
      generation_path: 'rerank_retry',
      winner_candidate_index: 1,
      pre_compaction_total_length: 2400,
      context_budget_limit: 1800,
      compaction_applied: true,
      compaction_details: {
        recent_chapters_context: { before: 1000, after: 600 },
        relevant_memories: { before: 500, after: 300 },
      },
    })).toBe(
      '候选 2/3 | 2468 字 | 路径：重排重试 | 胜出候选：1 | '
      + 'Context compacted: 2400 -> 1800/1800[Recent chapters context Relevant memories]',
    );
  });

  test('preserves unknown generation paths and degrades incomplete compaction safely', () => {
    expect(buildBatchGenerationCheckpointHint({
      generation_path: 'future_strategy',
      compaction_applied: true,
      compaction_details: {
        custom_context: { before: null, after: null },
      },
    })).toBe('路径：future_strategy | Context compacted fields [custom_context]');
    expect(buildBatchGenerationCheckpointHint(null)).toBe('');
  });
});
