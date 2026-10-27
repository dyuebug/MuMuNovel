import type { WritingStyle } from '../types';

export interface ProjectWritingStyleCacheEntry {
  styles: WritingStyle[];
  defaultStyleId?: number;
}

interface ProjectWritingStyleLoadFlight {
  globalGeneration: number;
  projectGeneration: number;
  promise: Promise<ProjectWritingStyleCacheEntry | undefined>;
}

export interface ProjectWritingStyleCache {
  get: (projectId: string) => ProjectWritingStyleCacheEntry | undefined;
  invalidate: (projectId?: string) => void;
  load: (
    projectId: string,
    loader: () => Promise<ProjectWritingStyleCacheEntry | undefined>,
  ) => Promise<ProjectWritingStyleCacheEntry | undefined>;
}

export const createProjectWritingStyleCache = (): ProjectWritingStyleCache => {
  const cache = new Map<string, ProjectWritingStyleCacheEntry>();
  const loadFlights = new Map<string, ProjectWritingStyleLoadFlight>();
  const projectGenerations = new Map<string, number>();
  let globalGeneration = 0;

  const getProjectGeneration = (projectId: string) => projectGenerations.get(projectId) ?? 0;
  const isCurrent = (
    projectId: string,
    flightGlobalGeneration: number,
    flightProjectGeneration: number,
  ) => (
    globalGeneration === flightGlobalGeneration
    && getProjectGeneration(projectId) === flightProjectGeneration
  );

  return {
    get: (projectId) => cache.get(projectId),
    invalidate: (projectId) => {
      if (!projectId) {
        globalGeneration += 1;
        cache.clear();
        return;
      }

      cache.delete(projectId);
      projectGenerations.set(projectId, getProjectGeneration(projectId) + 1);
    },
    load: async (projectId, loader) => {
      const cached = cache.get(projectId);
      if (cached) {
        return cached;
      }

      const flightGlobalGeneration = globalGeneration;
      const flightProjectGeneration = getProjectGeneration(projectId);
      const existingFlight = loadFlights.get(projectId);
      if (
        existingFlight
        && existingFlight.globalGeneration === flightGlobalGeneration
        && existingFlight.projectGeneration === flightProjectGeneration
      ) {
        return existingFlight.promise;
      }

      const promise = loader().then((entry) => {
        if (!isCurrent(projectId, flightGlobalGeneration, flightProjectGeneration)) {
          return undefined;
        }
        if (entry) {
          cache.set(projectId, entry);
        }
        return entry;
      });
      const flight: ProjectWritingStyleLoadFlight = {
        globalGeneration: flightGlobalGeneration,
        projectGeneration: flightProjectGeneration,
        promise,
      };
      loadFlights.set(projectId, flight);

      try {
        return await promise;
      } finally {
        if (loadFlights.get(projectId) === flight) {
          loadFlights.delete(projectId);
        }
      }
    },
  };
};

const projectWritingStyleCache = createProjectWritingStyleCache();

export const invalidateProjectWritingStyles = (projectId?: string): void => {
  projectWritingStyleCache.invalidate(projectId);
};

export const loadCachedProjectWritingStyles = (
  projectId: string,
  loader: () => Promise<ProjectWritingStyleCacheEntry | undefined>,
) => projectWritingStyleCache.load(projectId, loader);

export async function runProjectWritingStyleMutation<T>(
  mutation: () => Promise<T>,
  projectId?: string,
  invalidate: (targetProjectId?: string) => void = invalidateProjectWritingStyles,
): Promise<T> {
  const result = await mutation();
  invalidate(projectId);
  return result;
}
