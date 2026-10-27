import { useCallback } from 'react';
import { outlineApi } from '../../services/modules/outlines';
import { useStore } from '../../store';
import {
  loadProjectCollection,
  type ProjectCollectionRefreshMap,
  type RefreshCollectionOptions,
} from '../projects/collectionRefresh';
import type { Outline } from '../../types';

const outlineRefreshPromises: ProjectCollectionRefreshMap<Outline> = new Map();

export async function loadProjectOutlines(projectId?: string, options: RefreshCollectionOptions = {}) {
  return loadProjectCollection<Outline>({
    projectId,
    options,
    refreshPromises: outlineRefreshPromises,
    collection: 'outlines',
    request: (id) => outlineApi.getOutlines(id),
    updateStore: (outlines) => useStore.getState().setOutlines(outlines),
    errorLogLabel: 'Failed to load outlines:',
    errorMessage: 'Failed to load outlines',
  });
}

export function useOutlineQueries() {
  const refreshOutlines = useCallback(async (
    projectId?: string,
    options: RefreshCollectionOptions = {},
  ) => {
    return loadProjectOutlines(projectId, options);
  }, []);

  return {
    refreshOutlines,
  };
}
