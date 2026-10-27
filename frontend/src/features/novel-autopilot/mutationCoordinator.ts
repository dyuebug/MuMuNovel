import { resolveNovelAutopilotErrorMessage } from './errorMessage';

export interface NovelAutopilotMutationOptions<TResult> {
  operation: () => Promise<TResult>;
  fallbackErrorMessage: string;
  isActive: () => boolean;
  onStarted: () => void;
  onSucceeded: (result: TResult) => void;
  onFailed: (message: string) => void;
  afterSuccess?: (result: TResult) => Promise<void>;
}

export interface NovelAutopilotMutationCoordinator {
  execute: <TResult>(options: NovelAutopilotMutationOptions<TResult>) => Promise<TResult>;
  isInFlight: () => boolean;
}

export class NovelAutopilotMutationBusyError extends Error {
  constructor() {
    super('A novel autopilot mutation is already in flight');
    this.name = 'NovelAutopilotMutationBusyError';
  }
}

export class NovelAutopilotMutationOwnerInactiveError extends Error {
  constructor() {
    super('The novel autopilot mutation owner is no longer active');
    this.name = 'NovelAutopilotMutationOwnerInactiveError';
  }
}

export const executeNovelAutopilotMutation = async <TResult>({
  operation,
  fallbackErrorMessage,
  isActive,
  onStarted,
  onSucceeded,
  onFailed,
  afterSuccess,
}: NovelAutopilotMutationOptions<TResult>): Promise<TResult> => {
  if (!isActive()) {
    throw new NovelAutopilotMutationOwnerInactiveError();
  }
  onStarted();

  let result: TResult;
  try {
    result = await operation();
  } catch (error: unknown) {
    if (isActive()) {
      onFailed(resolveNovelAutopilotErrorMessage(error, fallbackErrorMessage));
    }
    throw error;
  }
  if (!isActive()) {
    throw new NovelAutopilotMutationOwnerInactiveError();
  }
  onSucceeded(result);
  await afterSuccess?.(result);
  return result;
};

export const createNovelAutopilotMutationCoordinator = (
): NovelAutopilotMutationCoordinator => {
  let flight: Promise<unknown> | null = null;

  return {
    execute: <TResult>(options: NovelAutopilotMutationOptions<TResult>) => {
      if (flight) {
        return Promise.reject(new NovelAutopilotMutationBusyError());
      }
      const { afterSuccess, ...mutationOptions } = options;
      const execution = executeNovelAutopilotMutation(mutationOptions);
      const managedExecution = execution.finally(() => {
        if (flight === managedExecution) {
          flight = null;
        }
      });
      flight = managedExecution;
      return managedExecution.then(async (result) => {
        await afterSuccess?.(result);
        return result;
      });
    },
    isInFlight: () => flight !== null,
  };
};
