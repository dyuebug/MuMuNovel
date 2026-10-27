import type {
  AutopilotProjectDataRevision,
  AutopilotProjectDataSource,
} from './projectDataRevision';

export interface AutopilotProjectDataRefreshOperations {
  refreshProject: () => Promise<unknown>;
  refreshCareers: () => Promise<unknown>;
  refreshCharacters: () => Promise<unknown>;
  refreshOutlines: () => Promise<unknown>;
  refreshChapters: () => Promise<unknown>;
}

export interface AutopilotProjectDataRefreshOwner {
  refresh: (projectId: string, revision: AutopilotProjectDataRevision) => Promise<void>;
  activate: () => void;
  dispose: () => void;
}

interface ProjectRefreshFlight {
  owner: symbol;
  revisionKey: string;
  promise: Promise<void>;
}

export interface AutopilotProjectDataRefreshFlightCoordinator {
  createOwner: () => AutopilotProjectDataRefreshOwner;
}

const startRefresh = (refresh: () => Promise<unknown>) => Promise.resolve().then(refresh);

export async function refreshAutopilotProjectDataSources(
  operations: AutopilotProjectDataRefreshOperations,
  sources: readonly AutopilotProjectDataSource[],
): Promise<void> {
  const refreshBySource: Record<AutopilotProjectDataSource, () => Promise<unknown>> = {
    project: operations.refreshProject,
    careers: operations.refreshCareers,
    characters: operations.refreshCharacters,
    outlines: operations.refreshOutlines,
    chapters: operations.refreshChapters,
  };
  const results = await Promise.allSettled(
    sources.map((source) => startRefresh(refreshBySource[source])),
  );
  const failures = results.filter(
    (result): result is PromiseRejectedResult => result.status === 'rejected',
  );
  if (failures.length) {
    throw new AggregateError(
      failures.map((failure) => failure.reason),
      'Failed to refresh project data after autopilot commit',
    );
  }
}

export function createAutopilotProjectDataRefreshFlightCoordinator(
  refreshProjectData: (
    projectId: string,
    revision: AutopilotProjectDataRevision,
  ) => Promise<void>,
): AutopilotProjectDataRefreshFlightCoordinator {
  const projectRefreshes = new Map<string, ProjectRefreshFlight>();

  return {
    createOwner: () => {
      const owner = Symbol('autopilot-project-data-refresh-owner');
      let active = true;

      return {
        refresh: async (projectId, revision) => {
          while (active) {
            const existing = projectRefreshes.get(projectId);
            if (existing) {
              if (existing.owner === owner && existing.revisionKey === revision.key) {
                return existing.promise;
              }
              try {
                await existing.promise;
              } catch {
                // Every newer revision or owner still needs its own complete refresh.
              }
              continue;
            }

            const refresh = refreshProjectData(projectId, revision).finally(() => {
              if (projectRefreshes.get(projectId)?.promise === refresh) {
                projectRefreshes.delete(projectId);
              }
            });
            projectRefreshes.set(projectId, {
              owner,
              revisionKey: revision.key,
              promise: refresh,
            });
            return refresh;
          }
        },
        activate: () => {
          active = true;
        },
        dispose: () => {
          active = false;
        },
      };
    },
  };
}
