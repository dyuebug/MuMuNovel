import { useEffect, useMemo, useState } from 'react';

import { createCompletedTaskRefreshRetryScheduler } from '../completedTaskRefresh';

export const useCompletedTaskRefreshRetry = (delayMs: number) => {
  const [retryTick, setRetryTick] = useState(0);
  const scheduler = useMemo(
    () => createCompletedTaskRefreshRetryScheduler(
      delayMs,
      () => setRetryTick((value) => value + 1),
    ),
    [delayMs],
  );

  useEffect(() => () => scheduler.cancel(), [scheduler]);

  return {
    retryTick,
    scheduleRetry: scheduler.schedule,
  };
};
