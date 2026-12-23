export function initializeChapterProjectWorkflow({
  projectId,
  activateAnalysisProject,
  refreshProjectData,
  loadWritingStyles,
  checkAndRestoreBatchTask,
}: {
  projectId: string | null;
  activateAnalysisProject: (projectId: string | null) => void;
  refreshProjectData: () => void;
  loadWritingStyles: () => Promise<void> | void;
  checkAndRestoreBatchTask: () => Promise<void> | void;
}): void {
  activateAnalysisProject(projectId);

  if (!projectId) {
    return;
  }

  refreshProjectData();
  void loadWritingStyles();
  void checkAndRestoreBatchTask();
}

export async function deleteChapterWithRefreshWorkflow({
  chapterId,
  deleteChapter,
  refreshChapters,
  reloadCurrentProject,
  onSuccess,
  onError,
  onRefreshError,
}: {
  chapterId: string;
  deleteChapter: (chapterId: string) => Promise<unknown>;
  refreshChapters: () => Promise<unknown> | unknown;
  reloadCurrentProject: () => Promise<void>;
  onSuccess: () => void;
  onError: (error: Error) => void;
  onRefreshError?: (error: Error) => void;
}): Promise<boolean> {
  try {
    await deleteChapter(chapterId);
  } catch (error) {
    onError(error instanceof Error ? error : new Error('Chapter deletion failed'));
    return false;
  }

  onSuccess();
  try {
    await Promise.all([refreshChapters(), reloadCurrentProject()]);
  } catch (error) {
    onRefreshError?.(error instanceof Error ? error : new Error('Project refresh failed'));
  }
  return true;
}
