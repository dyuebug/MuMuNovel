import type { Chapter, ChapterUpdate } from '../../../types';

export function chapterEditorValues(chapter: Chapter): ChapterUpdate {
  if (chapter.content === undefined) throw new Error('Missing chapter content');
  return { title: chapter.title, content: chapter.content ?? '' };
}
