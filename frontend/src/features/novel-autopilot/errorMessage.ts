import { getApiErrorMessage } from '../../utils/httpError';

export const resolveNovelAutopilotErrorMessage = (
  error: unknown,
  fallback: string,
): string => getApiErrorMessage(error, fallback);
