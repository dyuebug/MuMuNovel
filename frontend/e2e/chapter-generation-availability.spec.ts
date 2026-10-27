import { expect, test } from '@playwright/test';

import type { Chapter } from '../src/types';
import { buildChapterGenerationAvailability } from '../src/features/chapters/generationAvailability';

const chapter = (
  id: string,
  chapterNumber: number,
  content?: string,
): Chapter => ({
  id,
  project_id: 'project-generation-availability',
  title: `Chapter ${chapterNumber}`,
  chapter_number: chapterNumber,
  content,
  word_count: content?.length ?? 0,
  status: 'draft',
  created_at: '2026-08-12T00:00:00Z',
  updated_at: '2026-08-12T00:00:00Z',
});

test.describe('chapter generation availability', () => {
  test('allows the first incomplete chapter and blocks later chapter numbers', () => {
    const chapterOne = chapter('chapter-1', 1, 'completed');
    const chapterTwo = chapter('chapter-2', 2);
    const chapterThree = chapter('chapter-3', 3);
    const result = buildChapterGenerationAvailability([
      chapterOne,
      chapterTwo,
      chapterThree,
    ]);

    expect(result.firstIncompleteChapter).toBe(chapterTwo);
    expect(result.batchStartChapterOptions).toEqual([chapterTwo]);
    expect(result.chapterGenerationStateById).toEqual({
      'chapter-1': { canGenerate: true, disabledReason: '' },
      'chapter-2': { canGenerate: true, disabledReason: '' },
      'chapter-3': { canGenerate: false, disabledReason: '请先完成前序章节：2' },
    });
  });

  test('does not serialize incomplete subchapters with the same chapter number', () => {
    const chapterPartA = chapter('chapter-2-a', 2);
    const chapterPartB = chapter('chapter-2-b', 2);
    const chapterThree = chapter('chapter-3', 3);
    const result = buildChapterGenerationAvailability([
      chapterPartA,
      chapterPartB,
      chapterThree,
    ]);

    expect(result.batchStartChapterOptions).toEqual([chapterPartA, chapterPartB]);
    expect(result.chapterGenerationStateById['chapter-2-a']?.canGenerate).toBe(true);
    expect(result.chapterGenerationStateById['chapter-2-b']?.canGenerate).toBe(true);
    expect(result.chapterGenerationStateById['chapter-3']).toEqual({
      canGenerate: false,
      disabledReason: '请先完成前序章节：2, 2',
    });
  });

  test('treats whitespace-only content as incomplete and accumulates prior gaps', () => {
    const result = buildChapterGenerationAvailability([
      chapter('chapter-1', 1, '   '),
      chapter('chapter-2', 2),
      chapter('chapter-3', 3, 'existing'),
    ]);

    expect(result.chapterGenerationStateById['chapter-2']).toEqual({
      canGenerate: false,
      disabledReason: '请先完成前序章节：1',
    });
    expect(result.chapterGenerationStateById['chapter-3']).toEqual({
      canGenerate: false,
      disabledReason: '请先完成前序章节：1, 2',
    });
  });
});
