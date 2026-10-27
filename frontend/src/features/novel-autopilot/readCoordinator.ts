import type { LatestRequestFence } from './latestRequestFence';
import { resolveNovelAutopilotErrorMessage } from './errorMessage';

export interface NovelAutopilotReadOptions<TResult> {
  requestFence: LatestRequestFence;
  isOwnerActive: () => boolean;
  operation: () => Promise<TResult>;
  fallbackErrorMessage: string;
  isCancelledError: (error: unknown) => boolean;
  onStarted?: () => void;
  onSucceeded: (result: TResult) => void;
  afterSuccess?: (result: TResult) => Promise<void>;
  onFailed: (message: string) => void;
}

export const executeNovelAutopilotRead = async <TResult>({
  requestFence,
  isOwnerActive,
  operation,
  fallbackErrorMessage,
  isCancelledError,
  onStarted,
  onSucceeded,
  afterSuccess,
  onFailed,
}: NovelAutopilotReadOptions<TResult>): Promise<void> => {
  const request = requestFence.begin(isOwnerActive);
  if (!request.isCurrent()) {
    return;
  }
  onStarted?.();

  let result: TResult;
  try {
    result = await operation();
  } catch (error: unknown) {
    if (request.isCurrent() && !isCancelledError(error)) {
      onFailed(resolveNovelAutopilotErrorMessage(error, fallbackErrorMessage));
    }
    return;
  }
  if (!request.isCurrent()) {
    return;
  }
  onSucceeded(result);
  if (request.isCurrent()) {
    await afterSuccess?.(result);
  }
};
