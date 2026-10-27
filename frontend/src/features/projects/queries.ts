import { useCallback } from 'react';
import { projectApi } from '../../services/modules/projects';
import { normalizeStoreItems } from '../../store/storeMutationHelpers';
import { refreshProjectsToStore } from './storeSync';
import type { Project } from '../../types';

export function useProjectQueries() {
  const refreshProjects = useCallback(async () => {
    return refreshProjectsToStore();
  }, []);

  return {
    refreshProjects,
  };
}

export async function loadProjects() {
  const data = await projectApi.getProjects();
  return normalizeStoreItems<Project>(data);
}
