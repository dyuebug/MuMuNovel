export interface TrailingRefreshScheduler {
  request: (showRefreshing: boolean) => Promise<void>;
  reset: () => void;
}

export interface TrailingRefreshSchedulerOptions {
  runOnce: (showRefreshing: boolean) => Promise<void>;
  isActive: () => boolean;
}

export const createTrailingRefreshScheduler = ({
  runOnce,
  isActive,
}: TrailingRefreshSchedulerOptions): TrailingRefreshScheduler => {
  let flight: Promise<void> | null = null;
  let pending = false;
  let pendingIndicator = false;
  let generation = 0;

  const reset = () => {
    generation += 1;
    flight = null;
    pending = false;
    pendingIndicator = false;
  };

  const request = (showRefreshing: boolean): Promise<void> => {
    if (!isActive()) {
      return Promise.resolve();
    }
    if (flight) {
      pending = true;
      pendingIndicator ||= showRefreshing;
      return flight;
    }

    const requestGeneration = generation;
    const refreshLoop = (async () => {
      let nextShowRefreshing = showRefreshing;
      do {
        pending = false;
        pendingIndicator = false;
        await runOnce(nextShowRefreshing);
        nextShowRefreshing = pendingIndicator;
      } while (
        pending
        && generation === requestGeneration
        && isActive()
      );
    })();
    const managedFlight = refreshLoop.finally(() => {
      if (flight === managedFlight) {
        flight = null;
        pending = false;
        pendingIndicator = false;
      }
    });
    flight = managedFlight;
    return managedFlight;
  };

  return { request, reset };
};
