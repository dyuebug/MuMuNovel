import type {
  NovelAutopilotHumanDecisionEvent,
  NovelAutopilotStepRun,
} from './types';
import type { AutopilotProjectDataRevision } from './projectDataRevision';

export interface AutopilotProjectDataSyncOperations {
  buildRevision: (
    steps: NovelAutopilotStepRun[],
    humanDecisions: NovelAutopilotHumanDecisionEvent[],
  ) => AutopilotProjectDataRevision | null;
  refresh: (projectId: string, revision: AutopilotProjectDataRevision) => Promise<void>;
  isActive: () => boolean;
  onSynchronized: () => void;
  onError: (error: unknown) => void;
}

export interface AutopilotProjectDataSyncCoordinator {
  synchronize: (
    steps: NovelAutopilotStepRun[],
    humanDecisions: NovelAutopilotHumanDecisionEvent[],
  ) => Promise<void>;
  reset: () => void;
}

interface InFlightRevision {
  generation: number;
  key: string;
  promise: Promise<void>;
}

export const createAutopilotProjectDataSyncCoordinator = (
  projectId: string,
  operations: AutopilotProjectDataSyncOperations,
): AutopilotProjectDataSyncCoordinator => {
  let generation = 0;
  let completedRevision: AutopilotProjectDataRevision | null = null;
  let inFlightRevision: InFlightRevision | null = null;

  const isCurrent = (requestGeneration: number) => (
    requestGeneration === generation && operations.isActive()
  );

  return {
    synchronize: async (steps, humanDecisions) => {
      if (!operations.isActive()) {
        return;
      }
      const revision = operations.buildRevision(steps, humanDecisions);
      if (!revision || revision.key === completedRevision?.key) {
        return;
      }
      const changedSources = revision.sources.filter((source) => (
        revision.sourceFingerprints[source] !== completedRevision?.sourceFingerprints[source]
      ));
      if (!changedSources.length) {
        completedRevision = revision;
        operations.onSynchronized();
        return;
      }

      if (
        inFlightRevision
        && inFlightRevision.generation === generation
        && inFlightRevision.key === revision.key
      ) {
        return inFlightRevision.promise;
      }

      const requestGeneration = ++generation;
      const refreshPromise = (async () => {
        try {
          await operations.refresh(projectId, {
            ...revision,
            sources: changedSources,
          });
          if (isCurrent(requestGeneration)) {
            completedRevision = revision;
            operations.onSynchronized();
          }
        } catch (error: unknown) {
          if (isCurrent(requestGeneration)) {
            operations.onError(error);
          }
        }
      })();
      const managedPromise = refreshPromise.finally(() => {
        if (inFlightRevision?.promise === managedPromise) {
          inFlightRevision = null;
        }
      });
      inFlightRevision = {
        generation: requestGeneration,
        key: revision.key,
        promise: managedPromise,
      };
      return managedPromise;
    },
    reset: () => {
      generation += 1;
      completedRevision = null;
      inFlightRevision = null;
    },
  };
};
