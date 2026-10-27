import { expect, test } from '@playwright/test';

import type { Chapter } from '../src/types';
import {
  buildGroupedChapterViewModels,
  mergeChapterArrayPreservingReference,
  mergeGroupedChaptersPreservingReferences,
} from '../src/features/chapters/listViewModel';

const chapter = (
  id: string,
  chapterNumber: number,
  outlineId?: string,
  outlineOrder?: number,
  wordCount = 100,
): Chapter => ({
  id,
  project_id: 'project-list-view-model',
  title: `Chapter ${chapterNumber}`,
  chapter_number: chapterNumber,
  word_count: wordCount,
  status: 'draft',
  outline_id: outlineId,
  outline_title: outlineId ? `Outline ${outlineOrder}` : undefined,
  outline_order: outlineOrder,
  created_at: '2026-08-12T00:00:00Z',
  updated_at: '2026-08-12T00:00:00Z',
});

test.describe('chapter list view model', () => {
  test('groups chapters by outline order with uncategorized fallback and word totals', () => {
    const chapterOne = chapter('chapter-1', 1, 'outline-later', 2, 200);
    const chapterTwo = chapter('chapter-2', 2, 'outline-first', 1, 300);
    const chapterThree = chapter('chapter-3', 3, 'outline-first', 1, 400);
    const chapterFour = chapter('chapter-4', 4, undefined, undefined, 500);

    expect(buildGroupedChapterViewModels([
      chapterOne,
      chapterTwo,
      chapterThree,
      chapterFour,
    ])).toEqual([
      {
        key: 'outline-first',
        outlineId: 'outline-first',
        outlineTitle: 'Outline 1',
        outlineOrder: 1,
        chapters: [chapterTwo, chapterThree],
        totalWordCount: 700,
      },
      {
        key: 'outline-later',
        outlineId: 'outline-later',
        outlineTitle: 'Outline 2',
        outlineOrder: 2,
        chapters: [chapterOne],
        totalWordCount: 200,
      },
      {
        key: 'uncategorized',
        outlineId: null,
        outlineTitle: '未命名大纲',
        outlineOrder: 999,
        chapters: [chapterFour],
        totalWordCount: 500,
      },
    ]);
  });

  test('preserves arrays and unchanged group objects by chapter reference', () => {
    const chapterOne = chapter('chapter-1', 1, 'outline-a', 1);
    const chapterTwo = chapter('chapter-2', 2, 'outline-b', 2);
    const previousChapters = [chapterOne, chapterTwo];
    expect(mergeChapterArrayPreservingReference(
      previousChapters,
      [chapterOne, chapterTwo],
    )).toBe(previousChapters);

    const previousGroups = buildGroupedChapterViewModels(previousChapters);
    const sameGroups = mergeGroupedChaptersPreservingReferences(
      previousGroups,
      buildGroupedChapterViewModels([chapterOne, chapterTwo]),
    );
    expect(sameGroups).toBe(previousGroups);

    const changedChapterTwo = { ...chapterTwo, word_count: 250 };
    const changedGroups = mergeGroupedChaptersPreservingReferences(
      previousGroups,
      buildGroupedChapterViewModels([chapterOne, changedChapterTwo]),
    );
    expect(changedGroups).not.toBe(previousGroups);
    expect(changedGroups[0]).toBe(previousGroups[0]);
    expect(changedGroups[1]).not.toBe(previousGroups[1]);
  });
});
