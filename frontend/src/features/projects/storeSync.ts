import { message } from 'antd';

import { useBackgroundTaskStore } from '../../store/backgroundTasks';
import { useStore } from '../../store';
import { normalizeStoreItems } from '../../store/storeMutationHelpers';
import type { PaginationResponse, Project } from '../../types';

export interface SyncProjectOptions {
  preserveDifferentCurrentProject?: boolean;
}

export interface ProjectStoreSyncPort {
  addProject: (project: Project) => void;
  getCurrentProjectId: () => string | undefined;
  getProject: (projectId: string) => Promise<Project>;
  getProjects: () => Project[];
  listProjects: () => Promise<Project[] | PaginationResponse<Project>>;
  pruneTasksByProjectIds: (projectIds: string[]) => void;
  reportError: (message: string) => void;
  setCurrentProject: (project: Project | null) => void;
  setLoading: (loading: boolean) => void;
  setProjects: (projects: Project[]) => void;
  updateProject: (projectId: string, project: Project) => void;
}

const defaultPort: ProjectStoreSyncPort = {
  addProject: (project) => useStore.getState().addProject(project),
  getCurrentProjectId: () => useStore.getState().currentProject?.id,
  getProject: async (projectId) => {
    const { projectApi } = await import('../../services/modules/projects');
    return projectApi.getProject(projectId);
  },
  getProjects: () => useStore.getState().projects,
  listProjects: async () => {
    const { projectApi } = await import('../../services/modules/projects');
    return projectApi.getProjects();
  },
  pruneTasksByProjectIds: (projectIds) => (
    useBackgroundTaskStore.getState().pruneTasksByProjectIds(projectIds)
  ),
  reportError: (content) => {
    message.error(content);
  },
  setCurrentProject: (project) => useStore.getState().setCurrentProject(project),
  setLoading: (loading) => useStore.getState().setLoading(loading),
  setProjects: (projects) => useStore.getState().setProjects(projects),
  updateProject: (projectId, project) => (
    useStore.getState().updateProject(projectId, project)
  ),
};

interface ProjectListRefreshState {
  activeCount: number;
  latestRequestId: number;
}

const projectListRefreshStates = new WeakMap<ProjectStoreSyncPort, ProjectListRefreshState>();
const projectRefreshRevisions = new WeakMap<ProjectStoreSyncPort, Map<string, number>>();

const getProjectListRefreshState = (port: ProjectStoreSyncPort) => {
  const existing = projectListRefreshStates.get(port);
  if (existing) {
    return existing;
  }
  const created = { activeCount: 0, latestRequestId: 0 };
  projectListRefreshStates.set(port, created);
  return created;
};

const syncLoadedProjectToStore = (
  project: Project,
  options: SyncProjectOptions,
  port: ProjectStoreSyncPort,
) => {
  if (
    !options.preserveDifferentCurrentProject
    || port.getCurrentProjectId() === project.id
  ) {
    port.setCurrentProject(project);
  }

  if (port.getProjects().some((item) => item.id === project.id)) {
    port.updateProject(project.id, project);
  } else {
    port.addProject(project);
  }

  return project;
};

export async function syncProjectToStoreById(
  projectId: string,
  options: SyncProjectOptions = {},
  port: ProjectStoreSyncPort = defaultPort,
) {
  let revisions = projectRefreshRevisions.get(port);
  if (!revisions) {
    revisions = new Map<string, number>();
    projectRefreshRevisions.set(port, revisions);
  }
  const revision = (revisions.get(projectId) ?? 0) + 1;
  revisions.set(projectId, revision);

  const project = await port.getProject(projectId);
  if (revisions.get(projectId) !== revision) {
    return project;
  }
  return syncLoadedProjectToStore(project, options, port);
}

export async function refreshProjectsToStore(
  port: ProjectStoreSyncPort = defaultPort,
) {
  const state = getProjectListRefreshState(port);
  const requestId = state.latestRequestId + 1;
  state.latestRequestId = requestId;
  state.activeCount += 1;
  if (state.activeCount === 1) {
    port.setLoading(true);
  }

  try {
    const data = await port.listProjects();
    const projects = normalizeStoreItems<Project>(data);
    if (state.latestRequestId !== requestId) {
      return projects;
    }

    port.setProjects(projects);
    const currentProjectId = port.getCurrentProjectId();
    if (currentProjectId && !projects.some((project) => project.id === currentProjectId)) {
      port.setCurrentProject(null);
    }
    port.pruneTasksByProjectIds(projects.map((project) => project.id));
    return projects;
  } catch (error) {
    if (state.latestRequestId === requestId) {
      console.error('Failed to refresh projects:', error);
      port.reportError('Failed to refresh projects.');
    }
    return [];
  } finally {
    state.activeCount -= 1;
    if (state.activeCount === 0) {
      port.setLoading(false);
    }
  }
}
