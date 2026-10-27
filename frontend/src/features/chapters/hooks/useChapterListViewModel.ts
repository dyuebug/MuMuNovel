import { useMemo, useRef } from 'react';

import type { Chapter } from '../../../types';
import {
  buildGroupedChapterViewModels,
  mergeChapterArrayPreservingReference,
  mergeGroupedChaptersPreservingReferences,
  type GroupedChapterViewModel,
} from '../listViewModel';

export function useChapterListViewModel(chapters: Chapter[]) {
  const sortedChaptersCacheRef = useRef<Chapter[]>([]);
  const groupedChaptersCacheRef = useRef<GroupedChapterViewModel[]>([]);

  const sortedChapters = useMemo(() => {
    const nextSortedChapters = [...chapters].sort(
      (left, right) => left.chapter_number - right.chapter_number,
    );
    const mergedChapters = mergeChapterArrayPreservingReference(
      sortedChaptersCacheRef.current,
      nextSortedChapters,
    );
    sortedChaptersCacheRef.current = mergedChapters;
    return mergedChapters;
  }, [chapters]);

  const groupedChapters = useMemo(() => {
    const mergedGroups = mergeGroupedChaptersPreservingReferences(
      groupedChaptersCacheRef.current,
      buildGroupedChapterViewModels(sortedChapters),
    );
    groupedChaptersCacheRef.current = mergedGroups;
    return mergedGroups;
  }, [sortedChapters]);

  const expandedChapterGroupKeys = useMemo(
    () => groupedChapters.map((group) => group.key),
    [groupedChapters],
  );

  return {
    expandedChapterGroupKeys,
    groupedChapters,
    sortedChapters,
  };
}
