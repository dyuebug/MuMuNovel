import { useCallback, useEffect } from 'react';
import { Form, message } from 'antd';
import { generatedEditorPatch } from '../../../features/chapters/editorGeneration';
import type { GenerateChapterContentCompletionResult } from '../../../features/chapters/workflows/generationRuntime';
import { clearDraft, compareDraft, keepDraft, restoreDraft } from '../../../features/chapters/editorDraft';
import { submitChapterEditorUpdate } from '../../../features/chapters/editorSaveWorkflow';
import { useChapterDialogSession } from '../../../features/chapters/hooks/useChapterDialogSession';
import { silentRequestConfig } from '../../../services/core/httpClient';
import { projectApi } from '../../../services/modules/projects';
import { useStore } from '../../../store';
import type { Chapter, ChapterQualityMetrics, ChapterUpdate } from '../../../types';
import { chapterEditorValues } from './editorOpen';

interface ChapterEditorOptions {
  projectId: string | null;
  isPageActiveRef: { current: boolean };
  currentProjectIdRef: { current: string | null };
  loadDetails: (id: string) => Promise<Chapter | null>;
  cancelDetails: () => void;
  resetCockpit: (chapterNumber: number) => void;
  loadAvailableModels: () => Promise<unknown>;
  setChapterQualityMetrics: (metrics: ChapterQualityMetrics | null) => void;
  updateChapter: (id: string, values: ChapterUpdate) => Promise<unknown>;
}

export function useChapterEditor({
  projectId, isPageActiveRef, currentProjectIdRef, loadDetails, cancelDetails,
  resetCockpit, loadAvailableModels, setChapterQualityMetrics, updateChapter,
}: ChapterEditorOptions) {
  const [editorForm] = Form.useForm<ChapterUpdate>();
  const { chapterId, saving, open, close, save } = useChapterDialogSession(projectId);
  const setCurrentChapter = useStore((state) => state.setCurrentChapter);

  useEffect(() => () => {
    if (useStore.getState().currentChapter?.project_id === projectId) setCurrentChapter(null);
  }, [projectId, setCurrentChapter]);

  const handleOpenEditor = useCallback(async (id: string) => {
    const chapter = await loadDetails(id);
    if (!chapter || chapter.project_id !== projectId) return;
    const draft = restoreDraft(chapter);
    editorForm.setFieldsValue(draft ?? { ...chapterEditorValues(chapter), expected_revision: chapter.revision });
    setCurrentChapter(chapter);
    setChapterQualityMetrics(null);
    resetCockpit(chapter.chapter_number);
    open(id);
    void loadAvailableModels();
  }, [editorForm, loadAvailableModels, loadDetails, open, projectId, resetCockpit, setChapterQualityMetrics, setCurrentChapter]);

  const handleCloseEditor = useCallback(() => {
    cancelDetails();
    close();
    setChapterQualityMetrics(null);
    setCurrentChapter(null);
  }, [cancelDetails, close, setChapterQualityMetrics, setCurrentChapter]);

  const captureGenerationTarget = (id: string) => {
    const base = useStore.getState().currentChapter;
    return (result: GenerateChapterContentCompletionResult) => {
      if (!base || base.id !== id || base.project_id !== projectId || useStore.getState().currentChapter !== base) return;
      const patch = generatedEditorPatch(base, editorForm.getFieldsValue(true), result);
      if (!patch) {
        message.info('生成结果已就绪。当前草稿或章节版本已变化，请核对后再保存。');
        return;
      }
      editorForm.setFieldsValue(patch);
      if (result.content_source === 'chapter' && result.savedChapter) {
        setCurrentChapter({ ...base, ...result.savedChapter });
        clearDraft(base);
      } else {
        keepDraft(base, editorForm);
      }
    };
  };

  const handleEditorSubmit = (values: ChapterUpdate) => save(async (session, isEditorCurrent) => {
    const chapter = useStore.getState().currentChapter;
    if (!chapter || chapter.id !== session.chapterId || !chapter.revision || !values.expected_revision) {
      message.error('无法确认章节版本，草稿已保留。请刷新页面后重试。');
      return;
    }
    await submitChapterEditorUpdate({
      onConflict: async () => {
        const latest = await loadDetails(session.chapterId);
        if (!isEditorCurrent()) return;
        if (latest?.revision) compareDraft(latest, editorForm, isEditorCurrent);
        else message.error('章节版本冲突，无法读取最新版。请保留草稿后重试。');
      },
      editingId: session.chapterId,
      currentProjectId: session.projectId,
      values,
      updateChapter,
      setCurrentProject: useStore.getState().setCurrentProject,
      isEditorCurrent,
      isPageActiveRef,
      currentProjectIdRef,
      refreshProject: (id) => projectApi.getProject(id, silentRequestConfig()),
      notifications: message,
      closeEditor: () => {
        clearDraft(chapter);
        handleCloseEditor();
      },
    });
  });

  return { editingId: chapterId, saving, editorForm, captureGenerationTarget, handleOpenEditor, handleCloseEditor, handleEditorSubmit };
}
