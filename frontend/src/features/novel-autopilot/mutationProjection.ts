import type { NovelAutopilotWorkbenchAction } from './reducer';

export interface NovelAutopilotMutationProjectionOptions<TResult> {
  invalidateReads: () => void;
  dispatch: (action: NovelAutopilotWorkbenchAction) => void;
  onSucceeded: (result: TResult) => void;
}

export interface NovelAutopilotMutationProjection<TResult> {
  onStarted: () => void;
  onSucceeded: (result: TResult) => void;
  onFailed: (error: string) => void;
}

export const createNovelAutopilotMutationProjection = <TResult>({
  invalidateReads,
  dispatch,
  onSucceeded,
}: NovelAutopilotMutationProjectionOptions<TResult>): NovelAutopilotMutationProjection<TResult> => {
  const project = (action: () => void) => {
    invalidateReads();
    action();
  };

  return {
    onStarted: () => project(() => dispatch({ type: 'mutation_started' })),
    onSucceeded: (result) => project(() => onSucceeded(result)),
    onFailed: (error) => project(() => dispatch({ type: 'mutation_failed', error })),
  };
};
