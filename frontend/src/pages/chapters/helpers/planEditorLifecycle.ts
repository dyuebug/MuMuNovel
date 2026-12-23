import { useCallback, useState } from 'react';
import { message } from 'antd';
import { useChapterDialogSession } from '../../../features/chapters/hooks/useChapterDialogSession';
import { invalidateProjectCollectionFreshness } from '../../../features/projects/collectionRefresh';
import { chapterApi } from '../../../services/modules/chapters';
import { useStore } from '../../../store';
import type { Chapter, ChapterPlanUpdate } from '../../../types';
import { buildChapterPlanEditorModalState, type ChapterPlanEditorModalState } from './planEditorModal';

export function useChapterPlanEditor(projectId: string | null, refreshChapters: () => Promise<unknown>) {
  const { chapterId, open, close, save } = useChapterDialogSession(projectId);
  const [initial, setInitial] = useState<ChapterPlanEditorModalState | null>(null);

  const handleOpenPlanEditor = useCallback((chapter: Chapter) => {
    if (chapter.project_id !== projectId) return;
    try {
      setInitial(buildChapterPlanEditorModalState(chapter));
      open(chapter.id);
    } catch {
      message.error('Invalid chapter plan. The original plan was preserved.');
    }
  }, [open, projectId]);

  const handleSavePlan = (plan: ChapterPlanUpdate) => save(async (session, isCurrent) => {
    await chapterApi.updateExpansionPlan(session.chapterId, plan);
    invalidateProjectCollectionFreshness('chapters', session.projectId);
    if (isCurrent()) {
      message.success('Chapter plan saved.');
      close();
    }
    try {
      await refreshChapters();
    } catch {
      if (useStore.getState().currentProject?.id === session.projectId) {
        message.warning('Chapter plan was saved, but the chapter list could not be refreshed.');
      }
    }
  });

  return {
    planEditorModalState: chapterId ? initial : null,
    handleSavePlan,
    handleOpenPlanEditor,
    handleClosePlanEditor: close,
  };
}
