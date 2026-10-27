import { useCallback } from 'react';
import { chapterApi } from '../../services/modules/chapters';
import { useStore } from '../../store';
import {
  loadProjectCollection,
  type ProjectCollectionRefreshMap,
  type RefreshCollectionOptions,
} from '../projects/collectionRefresh';
import type { Chapter } from '../../types';

const chapterRefreshPromises: ProjectCollectionRefreshMap<Chapter> = new Map();

export async function loadProjectChapters(projectId?: string, options: RefreshCollectionOptions = {}) {
  return loadProjectCollection<Chapter>({
    projectId,
    options,
    refreshPromises: chapterRefreshPromises,
    collection: 'chapters',
    request: (id) => chapterApi.getChapters(id),
    updateStore: (chapters) => useStore.getState().setChapters(chapters),
    errorLogLabel: 'Failed to load chapters:',
    errorMessage: 'Failed to load chapters',
  });
}

export function useChapterQueries() {
  const refreshChapters = useCallback(async (
    projectId?: string,
    options: RefreshCollectionOptions = {},
  ) => {
    return loadProjectChapters(projectId, options);
  }, []);

  return {
    refreshChapters,
  };
}
