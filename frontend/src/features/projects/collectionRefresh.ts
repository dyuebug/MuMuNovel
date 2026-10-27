import { message } from 'antd';

import { useStore } from '../../store';
import type { PaginationResponse } from '../../types';

export type ProjectCollectionKey = 'characters' | 'outlines' | 'chapters';

export interface RefreshCollectionOptions {
  silent?: boolean;
  force?: boolean;
  throwOnError?: boolean;
}

export interface ProjectCollectionRefreshFlight<T> {
  generation: number;
  promise: Promise<T[]>;
}

export type ProjectCollectionRefreshMap<T> = Map<string, ProjectCollectionRefreshFlight<T>>;

export interface ProjectCollectionRefreshRuntime {
  getCurrentProjectId: () => string | undefined;
  logError: (label: string, error: unknown) => void;
  now: () => number;
  reportError: (message: string) => void;
}

const defaultRuntime: ProjectCollectionRefreshRuntime = {
  getCurrentProjectId: () => useStore.getState().currentProject?.id,
  logError: (label, error) => console.error(label, error),
  now: () => Date.now(),
  reportError: (content) => {
    message.error(content);
  },
};

const collectionLoadedAt: Record<ProjectCollectionKey, Map<string, number>> = {
  characters: new Map<string, number>(),
  outlines: new Map<string, number>(),
  chapters: new Map<string, number>(),
};

const collectionGenerations: Record<ProjectCollectionKey, Map<string, number>> = {
  characters: new Map<string, number>(),
  outlines: new Map<string, number>(),
  chapters: new Map<string, number>(),
};

const getProjectCollectionGeneration = (
  collection: ProjectCollectionKey,
  projectId: string,
) => collectionGenerations[collection].get(projectId) ?? 0;

const normalizeCollectionItems = <T>(data: T[] | PaginationResponse<T>): T[] =>
  Array.isArray(data) ? data : data.items || [];

const applyCallerErrorPolicy = async <T>(
  refresh: Promise<T[]>,
  options: RefreshCollectionOptions,
  runtime: ProjectCollectionRefreshRuntime,
  errorLogLabel: string,
  errorMessage: string,
): Promise<T[]> => {
  try {
    return await refresh;
  } catch (error) {
    runtime.logError(errorLogLabel, error);
    if (!options.silent) {
      runtime.reportError(errorMessage);
    }
    if (options.throwOnError) {
      throw error;
    }
    return [];
  }
};

export const isProjectCollectionFresh = (
  collection: ProjectCollectionKey,
  projectId: string,
  maxAgeMs = 5000,
  now = Date.now(),
) => {
  const loadedAt = collectionLoadedAt[collection].get(projectId);
  return typeof loadedAt === 'number' && now - loadedAt <= maxAgeMs;
};

export const invalidateProjectCollectionFreshness = (
  collection: ProjectCollectionKey,
  projectId?: string,
) => {
  if (!projectId) {
    return;
  }

  collectionLoadedAt[collection].delete(projectId);
  collectionGenerations[collection].set(
    projectId,
    getProjectCollectionGeneration(collection, projectId) + 1,
  );
};

export const invalidateAllProjectCollectionFreshness = (projectId?: string) => {
  if (!projectId) {
    return;
  }

  invalidateProjectCollectionFreshness('characters', projectId);
  invalidateProjectCollectionFreshness('outlines', projectId);
  invalidateProjectCollectionFreshness('chapters', projectId);
};

export async function loadProjectCollection<T>({
  projectId,
  options = {},
  refreshPromises,
  collection,
  request,
  updateStore,
  errorLogLabel,
  errorMessage,
  runtime = defaultRuntime,
}: {
  projectId?: string;
  options?: RefreshCollectionOptions;
  refreshPromises: ProjectCollectionRefreshMap<T>;
  collection: ProjectCollectionKey;
  request: (projectId: string) => Promise<T[] | PaginationResponse<T>>;
  updateStore: (items: T[]) => void;
  errorLogLabel: string;
  errorMessage: string;
  runtime?: ProjectCollectionRefreshRuntime;
}): Promise<T[]> {
  const id = projectId || runtime.getCurrentProjectId();
  if (!id) return [];
  const generation = getProjectCollectionGeneration(collection, id);

  while (true) {
    const existingFlight = refreshPromises.get(id);
    if (!existingFlight || existingFlight.generation !== generation) {
      break;
    }
    if (!options.force) {
      return applyCallerErrorPolicy(
        existingFlight.promise,
        options,
        runtime,
        errorLogLabel,
        errorMessage,
      );
    }
    try {
      await existingFlight.promise;
    } catch {
      // A forced refresh must still make its own request after an older request fails.
    }
    if (refreshPromises.get(id) === existingFlight) {
      refreshPromises.delete(id);
    }
  }

  if (getProjectCollectionGeneration(collection, id) !== generation) {
    return [];
  }

  const refreshPromise = request(id)
    .then(normalizeCollectionItems)
    .then((items) => {
      if (
        runtime.getCurrentProjectId() === id
        && getProjectCollectionGeneration(collection, id) === generation
      ) {
        updateStore(items);
        collectionLoadedAt[collection].set(id, runtime.now());
      }
      return items;
    });

  const refreshFlight = { generation, promise: refreshPromise };
  refreshPromises.set(id, refreshFlight);

  try {
    return await applyCallerErrorPolicy(
      refreshPromise,
      options,
      runtime,
      errorLogLabel,
      errorMessage,
    );
  } finally {
    if (refreshPromises.get(id) === refreshFlight) {
      refreshPromises.delete(id);
    }
  }
}
