import { useCallback, useEffect, useRef, useState } from 'react';
import { message } from 'antd';
import { silentRequestConfig } from '../../../services/core/httpClient';
import { chapterApi } from '../../../services/modules/chapters';
import { useStore } from '../../../store';
import type { Chapter } from '../../../types';
import { buildChapterReaderModalState } from './readerModal';

export function useChapterDetails(projectId: string | null) {
  const request = useRef<AbortController | null>(null);
  const [readingChapter, setReadingChapter] = useState<Chapter | null>(null);

  const cancelDetails = useCallback(() => {
    request.current?.abort();
    request.current = null;
  }, []);

  useEffect(() => {
    setReadingChapter(null);
    return cancelDetails;
  }, [projectId, cancelDetails]);

  const loadDetails = useCallback(async (id: string): Promise<Chapter | null> => {
    cancelDetails();
    if (!projectId) return null;
    const controller = new AbortController();
    request.current = controller;
    const { signal } = controller;
    const isCurrent = () => !signal.aborted && useStore.getState().currentProject?.id === projectId;
    try {
      const detail = await chapterApi.getChapter(id, silentRequestConfig({ signal }));
      if (!isCurrent()) return null;
      if (detail.id !== id || detail.project_id !== projectId ||
          (detail.content !== null && typeof detail.content !== 'string')) {
        throw new Error('Invalid chapter detail');
      }
      const summary = useStore.getState().chapters.find((item) => item.id === id);
      if (summary && summary.outline_id === detail.outline_id) {
        return {
          ...detail,
          outline_title: detail.outline_title ?? summary.outline_title,
          outline_order: detail.outline_order ?? summary.outline_order,
        };
      }
      return detail;
    } catch {
      if (isCurrent()) message.error('Failed to load chapter.');
      return null;
    } finally {
      if (request.current === controller) request.current = null;
    }
  }, [cancelDetails, projectId]);

  const handleReaderChapterChange = useCallback(async (id: string) => {
    const chapter = await loadDetails(id);
    if (chapter) setReadingChapter(chapter);
  }, [loadDetails]);

  const handleOpenReader = useCallback((chapter: Chapter) => {
    void handleReaderChapterChange(chapter.id);
  }, [handleReaderChapterChange]);

  const handleCloseReader = useCallback(() => {
    cancelDetails();
    setReadingChapter(null);
  }, [cancelDetails]);

  return {
    loadDetails,
    cancelDetails,
    chapterReaderModalState: buildChapterReaderModalState({
      readerVisible: readingChapter?.project_id === projectId,
      readingChapter,
    }),
    handleOpenReader,
    handleReaderChapterChange,
    handleCloseReader,
  };
}
