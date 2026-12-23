import { useCallback } from 'react';
import { Form, message } from 'antd';
import { useChapterDialogSession } from '../../../features/chapters/hooks/useChapterDialogSession';
import { useStore } from '../../../store';
import type { ChapterBasicFormValues, ChapterUpdate } from '../../../types';
import { chapterSettingsValues } from './modalOpen';

interface ChapterSettingsOptions {
  projectId: string | null;
  cancelDetails: () => void;
  updateChapter: (id: string, values: ChapterUpdate) => Promise<unknown>;
  refreshChapters: () => Promise<unknown>;
}

export function useChapterSettings({
  projectId, cancelDetails, updateChapter, refreshChapters,
}: ChapterSettingsOptions) {
  const [form] = Form.useForm<ChapterBasicFormValues>();
  const { chapterId, saving, open, close, save } = useChapterDialogSession(projectId);

  const openSettings = useCallback((id: string) => {
    const chapter = useStore.getState().chapters.find((item) => item.id === id);
    if (!chapter || chapter.project_id !== projectId) return;
    cancelDetails();
    form.setFieldsValue(chapterSettingsValues(chapter));
    open(id);
  }, [cancelDetails, form, open, projectId]);

  const submit = ({ title, status }: ChapterBasicFormValues) => save(async (session, isCurrent) => {
    try {
      await updateChapter(session.chapterId, { title, status });
    } catch {
      if (isCurrent()) message.error('Failed to update chapter.');
      return;
    }

    if (isCurrent()) {
      message.success('Chapter updated successfully.');
      close();
      form.resetFields();
    }

    try {
      await refreshChapters();
    } catch {
      if (useStore.getState().currentProject?.id === session.projectId) {
        message.warning('Chapter was saved, but the chapter list could not be refreshed.');
      }
    }
  });

  return { visible: chapterId !== null, form, saving, openSettings, close, submit };
}
