import type { novelAutopilotApi } from '../../services/modules/novelAutopilot';
import type {
  NovelAutopilotHumanDecisionEvent,
  NovelAutopilotRun,
  NovelAutopilotStepListResponse,
  NovelAutopilotStepRun,
} from './types';
import { isNovelAutopilotRunTerminal } from './types';

type LatestNovelAutopilotRunReadApi = Pick<
  typeof novelAutopilotApi,
  'listRuns' | 'listSteps'
>;

type NovelAutopilotRunReadApi = Pick<typeof novelAutopilotApi, 'getRun' | 'listSteps'>;

type NovelAutopilotStepReadApi = Pick<typeof novelAutopilotApi, 'listSteps'>;

export interface NovelAutopilotRunSnapshot {
  run: NovelAutopilotRun | null;
  steps: NovelAutopilotStepRun[];
  humanDecisions: NovelAutopilotHumanDecisionEvent[];
}

export interface LoadedNovelAutopilotRunSnapshot extends NovelAutopilotRunSnapshot {
  run: NovelAutopilotRun;
}

export const selectLatestNovelAutopilotRun = (runs: NovelAutopilotRun[]) => (
  runs.find((run) => !isNovelAutopilotRunTerminal(run.status)) ?? runs[0] ?? null
);

const buildRunSnapshot = (
  run: NovelAutopilotRun,
  stepResponse?: NovelAutopilotStepListResponse,
): LoadedNovelAutopilotRunSnapshot => ({
  run,
  steps: stepResponse?.items ?? [],
  humanDecisions: stepResponse?.human_decisions ?? [],
});

export const loadLatestNovelAutopilotRunSnapshot = async (
  api: LatestNovelAutopilotRunReadApi,
  projectId: string,
): Promise<NovelAutopilotRunSnapshot> => {
  const response = await api.listRuns(projectId);
  const run = selectLatestNovelAutopilotRun(response.items);
  if (!run) {
    return { run: null, steps: [], humanDecisions: [] };
  }
  return buildRunSnapshot(run, await api.listSteps(projectId, run.id));
};

export const loadNovelAutopilotRunSnapshot = async (
  api: NovelAutopilotRunReadApi,
  projectId: string,
  runId: string,
): Promise<LoadedNovelAutopilotRunSnapshot> => {
  const [runResponse, stepResponse] = await Promise.all([
    api.getRun(projectId, runId),
    api.listSteps(projectId, runId),
  ]);
  return buildRunSnapshot(runResponse.run, stepResponse);
};

export const loadNovelAutopilotStepsForRun = async (
  api: NovelAutopilotStepReadApi,
  projectId: string,
  run: NovelAutopilotRun,
): Promise<LoadedNovelAutopilotRunSnapshot> => (
  buildRunSnapshot(run, await api.listSteps(projectId, run.id))
);
