import { projectApi } from '../services/modules/projects';
import type { Project } from '../types';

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

export async function reloadChapterProjectWorkflow({
  projectId,
  isPageActiveRef,
  currentProjectIdRef,
  setCurrentProject,
}: {
  projectId?: string | null;
  isPageActiveRef?: { current: boolean };
  currentProjectIdRef?: { current: string | null };
  setCurrentProject: (project: Project | null) => void;
}): Promise<void> {
  if (!projectId) {
    return;
  }

  if (isPageActiveRef && !isPageActiveRef.current) {
    return;
  }

  const updatedProject = await projectApi.getProject(projectId);

  if ((isPageActiveRef && !isPageActiveRef.current) || (currentProjectIdRef && currentProjectIdRef.current !== projectId)) {
    return;
  }

  setCurrentProject(updatedProject);
}

export async function deleteChapterWithRefreshWorkflow({
  chapterId,
  deleteChapter,
  refreshChapters,
  reloadCurrentProject,
  onSuccess,
  onError,
}: {
  chapterId: string;
  deleteChapter: (chapterId: string) => Promise<unknown>;
  refreshChapters: () => Promise<unknown> | unknown;
  reloadCurrentProject: () => Promise<void>;
  onSuccess: () => void;
  onError: (error: Error) => void;
}): Promise<void> {
  try {
    await deleteChapter(chapterId);
    await refreshChapters();
    await reloadCurrentProject();
    onSuccess();
  } catch (error) {
    onError(error as Error);
  }
}
