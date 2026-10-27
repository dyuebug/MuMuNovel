import type {
  NovelAutopilotHumanDecisionEvent,
  NovelAutopilotRun,
  NovelAutopilotStepRun,
} from './types';

export interface NovelAutopilotWorkbenchState {
  run: NovelAutopilotRun | null;
  steps: NovelAutopilotStepRun[];
  humanDecisions: NovelAutopilotHumanDecisionEvent[];
  loading: boolean;
  refreshing: boolean;
  mutating: boolean;
  error: NovelAutopilotWorkbenchError | null;
  projectDataSyncError: string | null;
}

export type NovelAutopilotWorkbenchErrorSource = 'load' | 'refresh' | 'mutation';

export interface NovelAutopilotWorkbenchError {
  source: NovelAutopilotWorkbenchErrorSource;
  message: string;
}

export type NovelAutopilotWorkbenchAction =
  | { type: 'load_started' }
  | {
    type: 'load_succeeded';
    run: NovelAutopilotRun | null;
    steps: NovelAutopilotStepRun[];
    humanDecisions: NovelAutopilotHumanDecisionEvent[];
  }
  | { type: 'load_failed'; error: string }
  | { type: 'refresh_started' }
  | {
    type: 'refresh_succeeded';
    run: NovelAutopilotRun;
    steps: NovelAutopilotStepRun[];
    humanDecisions: NovelAutopilotHumanDecisionEvent[];
  }
  | { type: 'refresh_failed'; error: string }
  | { type: 'mutation_started' }
  | {
    type: 'create_succeeded';
    run: NovelAutopilotRun;
    steps: NovelAutopilotStepRun[];
    humanDecisions: NovelAutopilotHumanDecisionEvent[];
  }
  | { type: 'mutation_succeeded'; run: NovelAutopilotRun }
  | { type: 'mutation_failed'; error: string }
  | { type: 'project_data_sync_succeeded' }
  | { type: 'project_data_sync_failed'; error: string }
  | { type: 'dismiss_error' }
  | { type: 'reset' };

export const initialNovelAutopilotWorkbenchState: NovelAutopilotWorkbenchState = {
  run: null,
  steps: [],
  humanDecisions: [],
  loading: true,
  refreshing: false,
  mutating: false,
  error: null,
  projectDataSyncError: null,
};

const assertNever = (value: never): never => {
  throw new Error(`Unhandled novel autopilot action: ${JSON.stringify(value)}`);
};

const isOlderRunSnapshot = (
  current: NovelAutopilotRun | null,
  incoming: NovelAutopilotRun | null,
) => Boolean(
  current
  && incoming
  && current.id === incoming.id
  && incoming.version < current.version
);

const readSucceeded = (
  state: NovelAutopilotWorkbenchState,
  source: Exclude<NovelAutopilotWorkbenchErrorSource, 'mutation'>,
) => ({
  ...state,
  ...(source === 'load' ? { loading: false } : { refreshing: false }),
  error: state.error?.source === source ? null : state.error,
});

const readFailed = (
  state: NovelAutopilotWorkbenchState,
  source: Exclude<NovelAutopilotWorkbenchErrorSource, 'mutation'>,
  message: string,
) => ({
  ...state,
  ...(source === 'load' ? { loading: false } : { refreshing: false }),
  error: state.error?.source === 'mutation'
    ? state.error
    : { source, message },
});

const mutationSucceeded = (state: NovelAutopilotWorkbenchState) => ({
  ...state,
  refreshing: false,
  mutating: false,
  error: state.error?.source === 'mutation' ? null : state.error,
});

export const novelAutopilotWorkbenchReducer = (
  state: NovelAutopilotWorkbenchState,
  action: NovelAutopilotWorkbenchAction,
): NovelAutopilotWorkbenchState => {
  switch (action.type) {
    case 'load_started':
      return { ...state, loading: true, error: null };
    case 'load_succeeded':
      if (isOlderRunSnapshot(state.run, action.run)) {
        return {
          ...readSucceeded(state, 'load'),
          refreshing: false,
        };
      }
      return {
        ...readSucceeded(state, 'load'),
        run: action.run,
        steps: action.steps,
        humanDecisions: action.humanDecisions,
        refreshing: false,
      };
    case 'load_failed':
      return {
        ...readFailed(state, 'load', action.error),
        refreshing: false,
      };
    case 'refresh_started':
      return { ...state, refreshing: true };
    case 'refresh_succeeded':
      if (isOlderRunSnapshot(state.run, action.run)) {
        return readSucceeded(state, 'refresh');
      }
      return {
        ...readSucceeded(state, 'refresh'),
        run: action.run,
        steps: action.steps,
        humanDecisions: action.humanDecisions,
      };
    case 'refresh_failed':
      return readFailed(state, 'refresh', action.error);
    case 'mutation_started':
      return { ...state, mutating: true, error: null };
    case 'create_succeeded':
      return {
        ...state,
        run: action.run,
        steps: action.steps,
        humanDecisions: action.humanDecisions,
        loading: false,
        refreshing: false,
        mutating: false,
        error: null,
        projectDataSyncError: null,
      };
    case 'mutation_succeeded':
      if (isOlderRunSnapshot(state.run, action.run)) {
        return mutationSucceeded(state);
      }
      return {
        ...mutationSucceeded(state),
        run: action.run,
      };
    case 'mutation_failed':
      return {
        ...state,
        mutating: false,
        error: { source: 'mutation', message: action.error },
      };
    case 'project_data_sync_succeeded':
      return state.projectDataSyncError === null
        ? state
        : { ...state, projectDataSyncError: null };
    case 'project_data_sync_failed':
      return state.projectDataSyncError === action.error
        ? state
        : { ...state, projectDataSyncError: action.error };
    case 'dismiss_error':
      return { ...state, error: null };
    case 'reset':
      return initialNovelAutopilotWorkbenchState;
    default:
      return assertNever(action);
  }
};
