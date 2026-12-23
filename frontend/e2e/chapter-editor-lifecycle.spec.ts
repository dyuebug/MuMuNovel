import { expect, test } from '@playwright/test';

import {
  submitChapterEditorUpdate,
  type ChapterEditorNotifications,
} from '../src/features/chapters/editorSaveWorkflow';
import type { Project } from '../src/types';
import { deleteChapterWithRefreshWorkflow } from '../src/pages/chapters/helpers/projectCoordination';

const createNotifications = (events: string[]): ChapterEditorNotifications => ({
  success: (text) => events.push(`success: ${text}`),
  warning: (text) => events.push(`warning: ${text}`),
  error: (text) => events.push(`error: ${text}`),
});

test.describe('chapter editor save lifecycle', () => {
  test('does not replace the active project when the server returns an unexpected id', async () => {
    const events: string[] = [];
    await submitChapterEditorUpdate({
      editingId: 'chapter-1',
      currentProjectId: 'project-1',
      values: { content: 'Saved draft' },
      updateChapter: async () => undefined,
      setCurrentProject: () => events.push('project updated'),
      closeEditor: () => events.push('closed'),
      refreshProject: async () => ({ id: 'project-2' }) as Project,
      notifications: createNotifications(events),
    });
    expect(events).toEqual([
      'success: Chapter updated successfully.',
      'closed',
      'warning: Chapter was saved, but project data could not be refreshed.',
    ]);
  });

  test('a non-error deletion rejection prevents the follow-up creation or refresh', async () => {
    const events: string[] = [];
    const deleted = await deleteChapterWithRefreshWorkflow({
      chapterId: 'chapter-1',
      deleteChapter: () => Promise.reject(null),
      refreshChapters: () => events.push('chapter list'),
      reloadCurrentProject: async () => { events.push('project'); },
      onSuccess: () => events.push('success'),
      onError: (error) => events.push(error.message),
    });
    expect(deleted).toBe(false);
    expect(events).toEqual(['Chapter deletion failed']);
  });

  test('reports a chapter-save failure without refreshing or closing the editor', async () => {
    const events: string[] = [];
    let refreshCount = 0;

    await submitChapterEditorUpdate({
      editingId: 'chapter-1',
      currentProjectId: 'project-1',
      values: { content: 'Draft' },
      updateChapter: async () => {
        throw new Error('save failed');
      },
      setCurrentProject: () => events.push('project updated'),
      closeEditor: () => events.push('closed'),
      refreshProject: async () => {
        refreshCount += 1;
        return { id: 'project-1' } as Project;
      },
      notifications: createNotifications(events),
    });

    expect(events).toEqual(['error: Failed to update chapter.']);
    expect(refreshCount).toBe(0);
  });

  test('keeps a successful save successful when project refresh fails', async () => {
    const events: string[] = [];

    await submitChapterEditorUpdate({
      editingId: 'chapter-1',
      currentProjectId: 'project-1',
      values: { content: 'Saved draft' },
      updateChapter: async () => undefined,
      setCurrentProject: () => events.push('project updated'),
      closeEditor: () => events.push('closed'),
      refreshProject: async () => {
        throw new Error('refresh failed');
      },
      notifications: createNotifications(events),
    });

    expect(events).toEqual([
      'success: Chapter updated successfully.',
      'closed',
      'warning: Chapter was saved, but project data could not be refreshed.',
    ]);
  });

  test('does not apply a late project response after switching projects', async () => {
    const events: string[] = [];
    const activeProjectId = { current: 'project-1' };

    await submitChapterEditorUpdate({
      editingId: 'chapter-1',
      currentProjectId: 'project-1',
      values: { content: 'Saved draft' },
      updateChapter: async () => undefined,
      setCurrentProject: (project) => events.push(`project: ${project?.id}`),
      closeEditor: () => events.push('closed'),
      currentProjectIdRef: activeProjectId,
      refreshProject: async () => {
        activeProjectId.current = 'project-2';
        return { id: 'project-1' } as Project;
      },
      notifications: createNotifications(events),
    });

    expect(events).toEqual([
      'success: Chapter updated successfully.',
      'closed',
    ]);
  });

  test('a late save refreshes the same project without closing a newer editor', async () => {
    const events: string[] = [];
    let active = true;
    await submitChapterEditorUpdate({
      editingId: 'chapter-1',
      currentProjectId: 'project-1',
      values: { content: 'Saved draft' },
      updateChapter: async () => { active = false; },
      isEditorCurrent: () => active,
      setCurrentProject: (project) => events.push('project: ' + project?.id),
      closeEditor: () => events.push('closed'),
      refreshProject: async () => ({ id: 'project-1' }) as Project,
      notifications: createNotifications(events),
    });
    expect(events).toEqual(['project: project-1']);
  });

  test('does not update the departed project after a pending chapter save', async () => {
    const events: string[] = [];
    const activeProjectId = { current: 'project-1' };
    let completeSave: (() => void) | undefined;
    const saveRequest = new Promise<void>((resolve) => {
      completeSave = resolve;
    });

    const save = submitChapterEditorUpdate({
      editingId: 'chapter-1',
      currentProjectId: 'project-1',
      values: { content: 'Saved draft' },
      updateChapter: () => saveRequest,
      setCurrentProject: (project) => events.push(`project: ${project?.id}`),
      closeEditor: () => events.push('closed'),
      currentProjectIdRef: activeProjectId,
      refreshProject: async () => ({ id: 'project-1' }) as Project,
      notifications: createNotifications(events),
    });

    activeProjectId.current = 'project-2';
    completeSave?.();
    await save;

    expect(events).toEqual([]);
  });
});
