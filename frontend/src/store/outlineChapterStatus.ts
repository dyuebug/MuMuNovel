import type { Chapter, Outline } from '../types';

export const synchronizeOutlineChapterStatus = (
  outlines: Outline[],
  projectId: string | undefined,
  chapters: Chapter[],
): Outline[] => {
  if (!projectId) {
    return outlines;
  }

  const outlineIdsWithChapters = new Set(
    chapters
      .filter((chapter) => chapter.project_id === projectId && chapter.outline_id)
      .map((chapter) => chapter.outline_id as string),
  );
  let changed = false;
  const synchronizedOutlines = outlines.map((outline) => {
    if (outline.project_id !== projectId) {
      return outline;
    }

    const hasChapters = outlineIdsWithChapters.has(outline.id);
    if (outline.has_chapters === hasChapters) {
      return outline;
    }

    changed = true;
    return { ...outline, has_chapters: hasChapters };
  });

  return changed ? synchronizedOutlines : outlines;
};

export const markChapterOutlineAsExpanded = (
  outlines: Outline[],
  chapter: Chapter,
): Outline[] => {
  if (!chapter.outline_id) {
    return outlines;
  }

  let changed = false;
  const synchronizedOutlines = outlines.map((outline) => {
    if (
      outline.id !== chapter.outline_id
      || outline.project_id !== chapter.project_id
      || outline.has_chapters === true
    ) {
      return outline;
    }

    changed = true;
    return { ...outline, has_chapters: true };
  });

  return changed ? synchronizedOutlines : outlines;
};
