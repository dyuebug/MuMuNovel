import axios from 'axios';

export const getHttpStatus = (error: unknown): number | null => {
  if (!axios.isAxiosError(error)) {
    return null;
  }

  return error.response?.status ?? null;
};

export const getApiErrorMessage = (error: unknown, fallback: string): string => {
  if (typeof error !== 'object' || error === null) {
    return fallback;
  }

  const candidate = error as {
    response?: { data?: { detail?: unknown } };
    message?: unknown;
  };
  const detail = candidate.response?.data?.detail;
  if (typeof detail === 'string' && detail.trim()) {
    return detail;
  }

  return typeof candidate.message === 'string' && candidate.message.trim()
    ? candidate.message
    : fallback;
};

export const isServiceUnavailableError = (error: unknown): boolean =>
  getHttpStatus(error) === 503;
