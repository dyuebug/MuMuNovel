import {
  startSerialPolling,
  type SerialPollingOptions,
  type SerialPollingTimer,
} from '../../utils/serialPolling';

export type BackgroundTaskCenterPollingTimer = SerialPollingTimer;

export type BackgroundTaskCenterPollingOptions = Omit<SerialPollingOptions, 'intervalMs'> & {
  intervalMs?: number;
};

export const startBackgroundTaskCenterPolling = (
  poll: (isOwnerActive: () => boolean) => Promise<void>,
  options: BackgroundTaskCenterPollingOptions = {},
): (() => void) => {
  return startSerialPolling(poll, {
    ...options,
    intervalMs: options.intervalMs ?? 2000,
  });
};
