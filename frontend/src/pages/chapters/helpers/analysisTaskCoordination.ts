export function closeAnalysisWorkflow({
  analysisChapterId,
  projectId,
  isPageActiveRef,
  currentProjectIdRef,
  setAnalysisVisible,
  refreshChapterAnalysisTask,
  setAnalysisChapterId,
}: {
  analysisChapterId?: string | null;
  projectId?: string;
  isPageActiveRef?: { current: boolean };
  currentProjectIdRef?: { current: string | null };
  setAnalysisVisible: (value: boolean) => void;
  refreshChapterAnalysisTask: (chapterId: string) => Promise<void>;
  setAnalysisChapterId: (value: string | null) => void;
}): void {
  setAnalysisVisible(false);
  const chapterIdToRefresh = analysisChapterId;
  setAnalysisChapterId(null);

  if (isPageActiveRef && !isPageActiveRef.current) {
    return;
  }

  const activeProjectId = currentProjectIdRef?.current ?? projectId ?? null;
  if (chapterIdToRefresh && (!activeProjectId || activeProjectId === projectId)) {
    void refreshChapterAnalysisTask(chapterIdToRefresh)
      .catch((error) => {
        if (
          (isPageActiveRef && !isPageActiveRef.current)
          || (projectId && currentProjectIdRef && currentProjectIdRef.current !== projectId)
        ) {
          return;
        }
        console.error('Failed to refresh chapter analysis after closing modal.', error);
      });
  }
}
