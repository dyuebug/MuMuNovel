import {
  startSerialPolling,
  type SerialPollingTimer,
} from './serialPolling';

export interface SessionRefreshResult {
  remaining_minutes: number;
}

export interface SessionManagerRuntimePort {
  timer: SerialPollingTimer;
  now: () => number;
  getSessionExpireTime: () => number | null;
  refreshSession: () => Promise<SessionRefreshResult>;
  onMonitoringStarted: (remainingMinutes: number) => void;
  onMonitoringStopped: () => void;
  onWarning: (remainingMinutes: number) => void;
  onRefreshSucceeded: (result: SessionRefreshResult) => void;
  onExpired: () => Promise<void> | void;
}

export interface SessionManagerRuntimeOptions {
  checkIntervalMs?: number;
  refreshThresholdMs?: number;
  activityTimeoutMs?: number;
  warningThresholdMs?: number;
}

export interface SessionManagerRuntime {
  start: () => boolean;
  stop: () => void;
  markActivity: () => void;
  manualRefresh: () => Promise<boolean>;
  isActive: () => boolean;
}

const DEFAULT_CHECK_INTERVAL_MS = 60 * 1000;
const DEFAULT_REFRESH_THRESHOLD_MS = 30 * 60 * 1000;
const DEFAULT_ACTIVITY_TIMEOUT_MS = 30 * 60 * 1000;
const DEFAULT_WARNING_THRESHOLD_MS = 5 * 60 * 1000;

export const createSessionManagerRuntime = (
  port: SessionManagerRuntimePort,
  options: SessionManagerRuntimeOptions = {},
): SessionManagerRuntime => {
  const checkIntervalMs = options.checkIntervalMs ?? DEFAULT_CHECK_INTERVAL_MS;
  const refreshThresholdMs = options.refreshThresholdMs ?? DEFAULT_REFRESH_THRESHOLD_MS;
  const activityTimeoutMs = options.activityTimeoutMs ?? DEFAULT_ACTIVITY_TIMEOUT_MS;
  const warningThresholdMs = options.warningThresholdMs ?? DEFAULT_WARNING_THRESHOLD_MS;

  let generation = 0;
  let active = false;
  let warningShown = false;
  let lastActivityTime = port.now();
  let stopPolling: (() => void) | null = null;
  let refreshFlight: {
    generation: number;
    promise: Promise<boolean>;
  } | null = null;

  const notifyExpired = (ownerGeneration: number) => {
    if (generation !== ownerGeneration) return;
    stop();
    void Promise.resolve(port.onExpired()).catch(() => {
      // Expiration handling is best effort after the runtime has already stopped.
    });
  };

  const refreshForGeneration = (ownerGeneration: number): Promise<boolean> => {
    if (refreshFlight?.generation === ownerGeneration) {
      return refreshFlight.promise;
    }

    const flight = {
      generation: ownerGeneration,
      promise: Promise.resolve(false),
    };
    flight.promise = (async () => {
      let result: SessionRefreshResult;
      try {
        result = await port.refreshSession();
      } catch {
        if (generation === ownerGeneration) {
          notifyExpired(ownerGeneration);
        }
        return false;
      }

      if (generation !== ownerGeneration) {
        return false;
      }

      warningShown = false;
      try {
        port.onRefreshSucceeded(result);
      } catch {
        // A presentation callback must not turn a successful refresh into expiration.
      }
      return true;
    })().finally(() => {
      if (refreshFlight === flight) {
        refreshFlight = null;
      }
    });
    refreshFlight = flight;
    return flight.promise;
  };

  const checkSession = async (
    ownerGeneration: number,
    isPollingOwnerActive: () => boolean,
  ) => {
    if (
      !active
      || generation !== ownerGeneration
      || !isPollingOwnerActive()
    ) {
      return;
    }

    const expireAt = port.getSessionExpireTime();
    if (!expireAt) {
      stop();
      return;
    }

    const now = port.now();
    const remaining = expireAt - now;
    const remainingMinutes = Math.floor(remaining / 60000);
    if (remaining <= 0) {
      notifyExpired(ownerGeneration);
      return;
    }

    if (remaining <= warningThresholdMs && !warningShown) {
      warningShown = true;
      try {
        port.onWarning(remainingMinutes);
      } catch {
        // Warning presentation is best effort.
      }
    }

    if (
      remaining <= refreshThresholdMs
      && now - lastActivityTime < activityTimeoutMs
    ) {
      await refreshForGeneration(ownerGeneration);
    }
  };

  function stop() {
    const wasActive = active;
    active = false;
    generation += 1;
    warningShown = false;
    stopPolling?.();
    stopPolling = null;
    if (wasActive) {
      try {
        port.onMonitoringStopped();
      } catch {
        // Listener cleanup reporting must not interrupt runtime invalidation.
      }
    }
  }

  const start = () => {
    if (active) return false;

    const now = port.now();
    const expireAt = port.getSessionExpireTime();
    if (!expireAt || expireAt <= now) return false;

    active = true;
    generation += 1;
    warningShown = false;
    lastActivityTime = now;
    const ownerGeneration = generation;
    try {
      port.onMonitoringStarted(Math.floor((expireAt - now) / 60000));
    } catch {
      // Monitoring remains valid even if presentation setup fails.
    }

    const stopOwnerPolling = startSerialPolling(
      (isPollingOwnerActive) => checkSession(ownerGeneration, isPollingOwnerActive),
      {
        intervalMs: checkIntervalMs,
        timer: port.timer,
      },
    );
    if (active && generation === ownerGeneration) {
      stopPolling = stopOwnerPolling;
    } else {
      stopOwnerPolling();
    }
    return true;
  };

  return {
    start,
    stop,
    markActivity: () => {
      lastActivityTime = port.now();
    },
    manualRefresh: () => refreshForGeneration(generation),
    isActive: () => active,
  };
};
