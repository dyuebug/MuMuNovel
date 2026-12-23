import type { Chapter, ChapterBasicFormValues } from '../../../types';

export function chapterSettingsValues(chapter: Chapter): ChapterBasicFormValues {
  return {
    title: chapter.title,
    chapter_number: chapter.chapter_number,
    status: chapter.status === 'pending' ? 'draft' : chapter.status,
  };
}
