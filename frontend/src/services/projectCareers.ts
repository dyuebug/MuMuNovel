import api from './api';
import {
  createProjectCareerCache,
  type ProjectCareerCollection,
  type ProjectCareerRecord,
} from './projectCareerCache';

export type {
  CareerStage,
  ProjectCareerCollection,
  ProjectCareerRecord,
} from './projectCareerCache';

const projectCareerCache = createProjectCareerCache(async (projectId) => {
  const response = await api.get<unknown, {
    main_careers?: ProjectCareerRecord[];
    sub_careers?: ProjectCareerRecord[];
  }>('/careers', {
    params: { project_id: projectId },
  });

  return {
    mainCareers: response.main_careers || [],
    subCareers: response.sub_careers || [],
  };
});

export function getCachedProjectCareers(projectId: string) {
  return projectCareerCache.get(projectId);
}

export function invalidateProjectCareers(projectId?: string) {
  projectCareerCache.invalidate(projectId);
}

export async function loadProjectCareers(projectId: string): Promise<ProjectCareerCollection> {
  return projectCareerCache.load(projectId);
}

export async function preloadProjectCareers(projectId: string) {
  try {
    await loadProjectCareers(projectId);
  } catch (error) {
    console.error('preload careers failed:', error);
  }
}
