import type { ChapterUpdate, Project } from '../../types';

export interface ChapterEditorNotifications {
  success: (text: string) => void;
  warning: (text: string) => void;
  error: (text: string) => void;
}

export async function submitChapterEditorUpdate({
  editingId,
  currentProjectId,
  onConflict,
  values,
  updateChapter,
  setCurrentProject,
  closeEditor,
  isEditorCurrent = () => true,
  isPageActiveRef,
  currentProjectIdRef,
  refreshProject,
  notifications,
}: {
  editingId: string;
  currentProjectId: string;
  onConflict?: () => Promise<void>;
  values: ChapterUpdate;
  updateChapter: (id: string, values: ChapterUpdate) => Promise<unknown>;
  setCurrentProject: (project: Project | null) => void;
  closeEditor: () => void;
  isEditorCurrent?: () => boolean;
  isPageActiveRef?: { current: boolean };
  currentProjectIdRef?: { current: string | null };
  refreshProject: (projectId: string) => Promise<Project>;
  notifications: ChapterEditorNotifications;
}): Promise<void> {
  const isCurrentPage = () => (
    (!isPageActiveRef || isPageActiveRef.current)
    && (!currentProjectIdRef || currentProjectIdRef.current === currentProjectId)
  );

  try {
    await updateChapter(editingId, values);
  } catch (error) {
    if (!isCurrentPage() || !isEditorCurrent()) return;
    const response = (error as { response?: { status?: number } })?.response;
    if (response?.status === 409 && onConflict) {
      await onConflict();
      return;
    }
    notifications.error('Failed to update chapter.');
    return;
  }

  if (!isCurrentPage()) {
    return;
  }

  if (isEditorCurrent()) {
    notifications.success('Chapter updated successfully.');
    closeEditor();
  }

  try {
    const updatedProject = await refreshProject(currentProjectId);
    if (!isCurrentPage()) return;
    if (updatedProject.id !== currentProjectId) {
      throw new Error('Unexpected project in refresh response');
    }
    setCurrentProject(updatedProject);
  } catch {
    if (isCurrentPage()) {
      notifications.warning('Chapter was saved, but project data could not be refreshed.');
    }
  }
}
