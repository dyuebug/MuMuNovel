export interface CareerStage {
  level: number;
  name: string;
  description?: string;
}

export interface ProjectCareerRecord {
  id: string;
  project_id: string;
  name: string;
  type: 'main' | 'sub';
  description?: string;
  category?: string;
  stages: CareerStage[];
  max_stage: number;
  requirements?: string;
  special_abilities?: string;
  worldview_rules?: string;
  source: string;
}

export interface ProjectCareerCollection {
  mainCareers: ProjectCareerRecord[];
  subCareers: ProjectCareerRecord[];
}

interface ProjectCareerLoadFlight {
  version: number;
  promise: Promise<ProjectCareerCollection>;
}

export interface ProjectCareerCache {
  get: (projectId: string) => ProjectCareerCollection | undefined;
  invalidate: (projectId?: string) => void;
  load: (projectId: string) => Promise<ProjectCareerCollection>;
}

export const createProjectCareerCache = (
  loader: (projectId: string) => Promise<ProjectCareerCollection>,
): ProjectCareerCache => {
  const cache = new Map<string, ProjectCareerCollection>();
  const loadFlights = new Map<string, ProjectCareerLoadFlight>();
  const versions = new Map<string, number>();
  const getVersion = (projectId: string) => versions.get(projectId) ?? 0;

  return {
    get: (projectId) => cache.get(projectId),
    invalidate: (projectId) => {
      if (!projectId) {
        return;
      }
      cache.delete(projectId);
      versions.set(projectId, getVersion(projectId) + 1);
    },
    load: async (projectId) => {
      const cached = cache.get(projectId);
      if (cached) {
        return cached;
      }

      const version = getVersion(projectId);
      const existingFlight = loadFlights.get(projectId);
      if (existingFlight?.version === version) {
        return existingFlight.promise;
      }

      const promise = loader(projectId).then((careers) => {
        if (getVersion(projectId) === version) {
          cache.set(projectId, careers);
        }
        return careers;
      });
      const flight = { version, promise };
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
