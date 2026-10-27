export interface SerialPollingTimer {
  setTimeout: (callback: () => void, delayMs: number) => number;
  clearTimeout: (timerId: number) => void;
}

export interface SerialPollingOptions {
  intervalMs: number;
  initialDelayMs?: number;
  scheduleMode?: 'fixed-rate' | 'fixed-delay';
  now?: () => number;
  timer?: SerialPollingTimer;
  onError?: (error: unknown) => void;
}

const defaultTimer: SerialPollingTimer = {
  setTimeout: (callback, delayMs) => window.setTimeout(callback, delayMs),
  clearTimeout: (timerId) => window.clearTimeout(timerId),
};

export const startSerialPolling = (
  poll: (isOwnerActive: () => boolean) => Promise<void>,
  options: SerialPollingOptions,
): (() => void) => {
  const now = options.now ?? Date.now;
  const timer = options.timer ?? defaultTimer;
  let stopped = false;
  let timerId: number | null = null;

  const isOwnerActive = () => !stopped;

  const scheduleNextPoll = (elapsedMs: number) => {
    if (stopped) return;
    const delayMs = options.scheduleMode === 'fixed-delay'
      ? options.intervalMs
      : Math.max(0, options.intervalMs - elapsedMs);
    timerId = timer.setTimeout(() => {
      timerId = null;
      void runPoll();
    }, delayMs);
  };

  const runPoll = async () => {
    if (stopped) return;
    const startedAt = now();
    try {
      await poll(isOwnerActive);
    } catch (error: unknown) {
      try {
        options.onError?.(error);
      } catch {
        stopped = true;
      }
    } finally {
      scheduleNextPoll(now() - startedAt);
    }
  };

  if ((options.initialDelayMs ?? 0) > 0) {
    timerId = timer.setTimeout(() => {
      timerId = null;
      void runPoll();
    }, options.initialDelayMs ?? 0);
  } else {
    void runPoll();
  }

  return () => {
    stopped = true;
    if (timerId !== null) {
      timer.clearTimeout(timerId);
      timerId = null;
    }
  };
};
