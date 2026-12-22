import type { Chapter } from '../../types';
import { hasChapterContent } from './chapterContent';

export type ChapterGenerationStateMap = Record<string, {
  canGenerate: boolean;
  disabledReason: string;
} | undefined>;

export interface ChapterGenerationAvailability {
  chapterGenerationStateById: ChapterGenerationStateMap;
  batchStartChapterOptions: Chapter[];
  firstIncompleteChapter?: Chapter;
}

export function buildChapterGenerationAvailability(
  sortedChapters: Chapter[],
): ChapterGenerationAvailability {
  const chapterGenerationStateById: ChapterGenerationStateMap = {};
  const batchStartChapterOptions: Chapter[] = [];
  let incompletePreviousChapterLabel = '';
  let currentChapterNumber: number | null = null;
  let currentChapterGroup: Array<{ chapter: Chapter; hasContent: boolean }> = [];
  let firstIncompleteChapter: Chapter | undefined;

  const appendIncompleteChapterNumber = (chapterNumber: number) => {
    incompletePreviousChapterLabel = incompletePreviousChapterLabel
      ? `${incompletePreviousChapterLabel}, ${chapterNumber}`
      : `${chapterNumber}`;
  };

  const flushChapterGroup = () => {
    currentChapterGroup.forEach(({ chapter, hasContent }) => {
      if (!hasContent) {
        appendIncompleteChapterNumber(chapter.chapter_number);
      }
    });
    currentChapterGroup = [];
  };

  sortedChapters.forEach((chapter) => {
    if (currentChapterNumber !== null && chapter.chapter_number !== currentChapterNumber) {
      flushChapterGroup();
    }

    currentChapterNumber = chapter.chapter_number;
    const hasContent = hasChapterContent(chapter);
    firstIncompleteChapter ??= hasContent ? undefined : chapter;
    const disabledReason = incompletePreviousChapterLabel
      ? `请先完成前序章节：${incompletePreviousChapterLabel}`
      : '';

    chapterGenerationStateById[chapter.id] = {
      canGenerate: disabledReason === '',
      disabledReason,
    };
    if (!hasContent && disabledReason === '') {
      batchStartChapterOptions.push(chapter);
    }
    currentChapterGroup.push({ chapter, hasContent });
  });

  return {
    chapterGenerationStateById,
    batchStartChapterOptions,
    firstIncompleteChapter,
  };
}
