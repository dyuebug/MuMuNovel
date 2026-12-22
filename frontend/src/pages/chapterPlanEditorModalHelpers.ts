import type { Chapter } from '../types';
import { buildChapterPlanEditorData, type ChapterPlanEditorData } from './chapterPlanEditorDataHelpers';

export type ChapterPlanEditorModalState = ChapterPlanEditorData & {
  visible: boolean;
  projectId: string;
};

export function buildChapterPlanEditorModalState(chapter: Chapter): ChapterPlanEditorModalState {
  return { ...buildChapterPlanEditorData(chapter), visible: true, projectId: chapter.project_id };
}
