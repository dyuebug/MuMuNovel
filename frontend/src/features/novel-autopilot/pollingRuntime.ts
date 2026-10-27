import {
  startSerialPolling,
  type SerialPollingOptions,
} from '../../utils/serialPolling';

export type NovelAutopilotPollingOptions = Partial<Pick<
  SerialPollingOptions,
  'now' | 'timer'
>> & {
  intervalMs: number;
  onError?: (error: unknown) => void;
};

export const startNovelAutopilotPolling = (
  refresh: (isOwnerActive: () => boolean) => Promise<void>,
  options: NovelAutopilotPollingOptions,
): (() => void) => startSerialPolling(refresh, {
  intervalMs: options.intervalMs,
  initialDelayMs: options.intervalMs,
  now: options.now,
  timer: options.timer,
  onError: options.onError,
});
