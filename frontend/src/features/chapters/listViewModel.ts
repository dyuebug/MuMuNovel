import type { Chapter } from '../../types';

export interface GroupedChapterViewModel {
  key: string;
  outlineId: string | null;
  outlineTitle: string;
  outlineOrder: number;
  chapters: Chapter[];
  totalWordCount: number;
}

export const areChapterReferenceArraysEqual = (left: Chapter[], right: Chapter[]) => (
  left.length === right.length
  && left.every((chapter, index) => chapter === right[index])
);

export const mergeChapterArrayPreservingReference = (
  previousChapters: Chapter[],
  nextChapters: Chapter[],
): Chapter[] => (
  areChapterReferenceArraysEqual(previousChapters, nextChapters)
    ? previousChapters
    : nextChapters
);

export const buildGroupedChapterViewModels = (
  sortedChapters: Chapter[],
): GroupedChapterViewModel[] => {
  const groups: Record<string, GroupedChapterViewModel> = {};
  sortedChapters.forEach((chapter) => {
    const key = chapter.outline_id || 'uncategorized';
    if (!groups[key]) {
      groups[key] = {
        key,
        outlineId: chapter.outline_id || null,
        outlineTitle: chapter.outline_title || '未命名大纲',
        outlineOrder: chapter.outline_order ?? 999,
        chapters: [],
        totalWordCount: 0,
      };
    }
    groups[key].chapters.push(chapter);
    groups[key].totalWordCount += chapter.word_count || 0;
  });
  return Object.values(groups).sort((left, right) => left.outlineOrder - right.outlineOrder);
};

export const mergeGroupedChaptersPreservingReferences = (
  previousGroups: GroupedChapterViewModel[],
  nextGroups: GroupedChapterViewModel[],
): GroupedChapterViewModel[] => {
  if (nextGroups.length === 0) {
    return previousGroups.length === 0 ? previousGroups : nextGroups;
  }

  const previousGroupMap = new Map(previousGroups.map((group) => [group.key, group]));
  const mergedGroups = nextGroups.map((group) => {
    const previousGroup = previousGroupMap.get(group.key);
    if (
      previousGroup
      && previousGroup.outlineId === group.outlineId
      && previousGroup.outlineTitle === group.outlineTitle
      && previousGroup.outlineOrder === group.outlineOrder
      && previousGroup.totalWordCount === group.totalWordCount
      && areChapterReferenceArraysEqual(previousGroup.chapters, group.chapters)
    ) {
      return previousGroup;
    }
    return group;
  });

  return previousGroups.length === mergedGroups.length
    && previousGroups.every((group, index) => group === mergedGroups[index])
    ? previousGroups
    : mergedGroups;
};
