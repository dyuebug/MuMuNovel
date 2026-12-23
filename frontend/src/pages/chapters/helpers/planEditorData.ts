import { parseChapterPlan } from '../../../features/chapters/expansionPlan';
import type { Chapter, ExpansionPlanData } from '../../../types';

export type ChapterPlanEditorData = {
  chapterSummary: string | null;
  planData: ExpansionPlanData | null;
};

export function buildChapterPlanEditorData(
  chapter: Chapter,
): ChapterPlanEditorData {
  return {
    chapterSummary: chapter.summary || null,
    planData: chapter.expansion_plan ? parseChapterPlan(chapter.expansion_plan) : null,
  };
}