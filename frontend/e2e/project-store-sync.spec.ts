import { expect, test } from '@playwright/test';

import {
  refreshProjectsToStore,
  syncProjectToStoreById,
  type ProjectStoreSyncPort,
} from '../src/features/projects/storeSync';
import type { Project } from '../src/types';

const project = (id: string): Project => ({
  id,
  title: id,
  current_words: 0,
  status: 'planning',
  outline_mode: 'one-to-one',
  created_at: '2026-08-13T00:00:00Z',
  updated_at: '2026-08-13T00:00:00Z',
});

const createPort = (initialProjectId?: string) => {
  let currentProjectId = initialProjectId;
  let projects: Project[] = initialProjectId ? [project(initialProjectId)] : [];
  const loadingStates: boolean[] = [];
  const prunedProjectIds: string[][] = [];
  const reportedErrors: string[] = [];
  const pendingLists: Array<{
    resolve: (projects: Project[]) => void;
    reject: (error: unknown) => void;
  }> = [];
  const pendingProjects: Array<{
    projectId: string;
    resolve: (project: Project) => void;
  }> = [];

  const port: ProjectStoreSyncPort = {
    addProject: (item) => {
      projects = [...projects, item];
    },
    getCurrentProjectId: () => currentProjectId,
    getProject: (projectId) => new Promise<Project>((resolve) => {
      pendingProjects.push({ projectId, resolve });
    }),
    getProjects: () => projects,
    listProjects: () => new Promise<Project[]>((resolve, reject) => {
      pendingLists.push({ resolve, reject });
    }),
    pruneTasksByProjectIds: (projectIds) => prunedProjectIds.push(projectIds),
    reportError: (message) => reportedErrors.push(message),
    setCurrentProject: (item) => {
      currentProjectId = item?.id;
    },
    setLoading: (loading) => loadingStates.push(loading),
    setProjects: (items) => {
      projects = items;
    },
    updateProject: (projectId, item) => {
      projects = projects.map((existing) => existing.id === projectId ? item : existing);
    },
  };

  return {
    port,
    pendingLists,
    pendingProjects,
    getCurrentProjectId: () => currentProjectId,
    getLoadingStates: () => loadingStates,
    getProjects: () => projects,
    getPrunedProjectIds: () => prunedProjectIds,
    getReportedErrors: () => reportedErrors,
    setCurrentProjectId: (projectId?: string) => {
      currentProjectId = projectId;
    },
  };
};

test.describe('project Store synchronization', () => {
  test('preserves a different active project while upserting a background refresh', async () => {
    const runtime = createPort('project-2');

    const refresh = syncProjectToStoreById(
      'project-1',
      { preserveDifferentCurrentProject: true },
      runtime.port,
    );
    runtime.pendingProjects[0]?.resolve(project('project-1'));
    await refresh;

    expect(runtime.getCurrentProjectId()).toBe('project-2');
    expect(runtime.getProjects().map((item) => item.id)).toEqual(['project-2', 'project-1']);
  });

  test('lets only the latest overlapping project response update state', async () => {
    const runtime = createPort('project-1');
    const olderRefresh = syncProjectToStoreById(
      'project-1',
      { preserveDifferentCurrentProject: true },
      runtime.port,
    );
    const newerRefresh = syncProjectToStoreById(
      'project-1',
      { preserveDifferentCurrentProject: true },
      runtime.port,
    );
    const olderProject = { ...project('project-1'), current_words: 100 };
    const newerProject = { ...project('project-1'), current_words: 200 };

    runtime.pendingProjects[1]?.resolve(newerProject);
    await expect(newerRefresh).resolves.toEqual(newerProject);
    runtime.pendingProjects[0]?.resolve(olderProject);
    await expect(olderRefresh).resolves.toEqual(olderProject);

    expect(runtime.getProjects()).toEqual([newerProject]);
    expect(runtime.getCurrentProjectId()).toBe('project-1');
  });

  test('checks the active project after the list request resolves', async () => {
    const runtime = createPort('project-1');
    const refresh = refreshProjectsToStore(runtime.port);
    runtime.setCurrentProjectId('project-2');
    runtime.pendingLists[0]?.resolve([project('project-2')]);

    await expect(refresh).resolves.toEqual([project('project-2')]);
    expect(runtime.getCurrentProjectId()).toBe('project-2');
    expect(runtime.getPrunedProjectIds()).toEqual([['project-2']]);
  });

  test('lets only the latest overlapping response update state and keeps loading active', async () => {
    const runtime = createPort('project-1');
    const olderRefresh = refreshProjectsToStore(runtime.port);
    const newerRefresh = refreshProjectsToStore(runtime.port);

    runtime.pendingLists[1]?.resolve([project('project-2')]);
    await expect(newerRefresh).resolves.toEqual([project('project-2')]);
    expect(runtime.getProjects()).toEqual([project('project-2')]);
    expect(runtime.getLoadingStates()).toEqual([true]);

    runtime.pendingLists[0]?.resolve([project('project-1')]);
    await expect(olderRefresh).resolves.toEqual([project('project-1')]);
    expect(runtime.getProjects()).toEqual([project('project-2')]);
    expect(runtime.getPrunedProjectIds()).toEqual([['project-2']]);
    expect(runtime.getLoadingStates()).toEqual([true, false]);
  });

  test('does not surface an obsolete request failure after a newer refresh starts', async () => {
    const runtime = createPort('project-1');
    const olderRefresh = refreshProjectsToStore(runtime.port);
    const newerRefresh = refreshProjectsToStore(runtime.port);

    runtime.pendingLists[0]?.reject(new Error('obsolete failure'));
    await expect(olderRefresh).resolves.toEqual([]);
    expect(runtime.getReportedErrors()).toEqual([]);

    runtime.pendingLists[1]?.resolve([project('project-1')]);
    await expect(newerRefresh).resolves.toEqual([project('project-1')]);
    expect(runtime.getLoadingStates()).toEqual([true, false]);
  });
});
