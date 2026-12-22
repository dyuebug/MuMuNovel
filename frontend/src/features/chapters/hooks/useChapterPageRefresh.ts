import { useCallback, useEffect, useMemo } from 'react';
import { projectApi } from '../../../services/modules/projects';
import { useStore } from '../../../store';
import type { Chapter } from '../../../types';
import { loadProjectChapters } from '../queries';
import { createChapterPageRefresh, refreshChapterProjectPageData } from '../workflows/generationDataRefresh';

interface ChapterPageRefreshOptions {
  projectId: string | null;
  currentProjectIdRef: { current: string | null };
  isPageActiveRef: { current: boolean };
  loadAnalysisTasks: (chapters: Chapter[]) => Promise<void>;
}

export function useChapterPageRefresh({
  projectId, currentProjectIdRef, isPageActiveRef, loadAnalysisTasks,
}: ChapterPageRefreshOptions) {
  const runRefresh = useMemo(createChapterPageRefresh, []);
  const isCurrent = useCallback(() => (
    isPageActiveRef.current && currentProjectIdRef.current === projectId
    && useStore.getState().currentProject?.id === projectId
  ), [currentProjectIdRef, isPageActiveRef, projectId]);

  const reloadCurrentProject = useCallback(async () => {
    if (!projectId || !isCurrent()) return;
    const project = await projectApi.getProject(projectId);
    if (isCurrent() && project.id === projectId) useStore.getState().setCurrentProject(project);
  }, [isCurrent, projectId]);

  const refreshAfterWrite = useCallback(async () => {
    if (!projectId || !isCurrent()) return [];
    return loadProjectChapters(projectId, { silent: true, throwOnError: true, force: true });
  }, [isCurrent, projectId]);

  const requestChapterProjectDataRefresh = useCallback(() => {
    if (!projectId || !isCurrent()) return;
    void runRefresh(projectId, () => refreshChapterProjectPageData(projectId, {
      refreshChapters: (id) => loadProjectChapters(id, { throwOnError: true }),
      refreshProject: reloadCurrentProject,
      refreshAnalysis: async (chapters) => {
        if (isCurrent()) await loadAnalysisTasks(chapters);
      },
    })).catch((error) => {
      if (isCurrent()) console.error('Failed to refresh chapter data', error);
    });
  }, [isCurrent, loadAnalysisTasks, projectId, reloadCurrentProject, runRefresh]);

  useEffect(() => {
    const refreshWhenActive = () => {
      if (document.visibilityState === 'visible') {
        requestChapterProjectDataRefresh();
      }
    };

    window.addEventListener('focus', refreshWhenActive);
    document.addEventListener('visibilitychange', refreshWhenActive);
    return () => {
      window.removeEventListener('focus', refreshWhenActive);
      document.removeEventListener('visibilitychange', refreshWhenActive);
    };
  }, [requestChapterProjectDataRefresh]);

  return { reloadCurrentProject, refreshAfterWrite, requestChapterProjectDataRefresh };
}
