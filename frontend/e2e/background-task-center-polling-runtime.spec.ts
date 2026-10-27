import { expect, test } from '@playwright/test';

import {
  startBackgroundTaskCenterPolling,
  type BackgroundTaskCenterPollingTimer,
} from '../src/features/background-tasks/backgroundTaskCenterPollingRuntime';

const flushMicrotasks = async () => {
  await Promise.resolve();
  await Promise.resolve();
};

const createTimerHarness = () => {
  let nextTimerId = 0;
  const callbacks = new Map<number, { callback: () => void; delayMs: number }>();
  const timer: BackgroundTaskCenterPollingTimer = {
    setTimeout: (callback, delayMs) => {
      nextTimerId += 1;
      callbacks.set(nextTimerId, { callback, delayMs });
      return nextTimerId;
    },
    clearTimeout: (timerId) => {
      callbacks.delete(timerId);
    },
  };
  return {
    timer,
    pendingCount: () => callbacks.size,
    pendingDelays: () => [...callbacks.values()].map(({ delayMs }) => delayMs),
    runNext: () => {
      const entry = callbacks.entries().next().value as [
        number,
        { callback: () => void; delayMs: number },
      ] | undefined;
      if (!entry) throw new Error('No scheduled poll');
      callbacks.delete(entry[0]);
      entry[1].callback();
    },
  };
};

test.describe('background task center polling runtime', () => {
  test('schedules the next poll only after the current request settles', async () => {
    const timer = createTimerHarness();
    const releases: Array<() => void> = [];
    let activeRequests = 0;
    let maxActiveRequests = 0;
    let pollCount = 0;

    const stop = startBackgroundTaskCenterPolling(async () => {
      pollCount += 1;
      activeRequests += 1;
      maxActiveRequests = Math.max(maxActiveRequests, activeRequests);
      await new Promise<void>((resolve) => releases.push(resolve));
      activeRequests -= 1;
    }, { timer: timer.timer, intervalMs: 10 });

    expect(pollCount).toBe(1);
    expect(timer.pendingCount()).toBe(0);

    releases.shift()?.();
    await flushMicrotasks();
    expect(timer.pendingCount()).toBe(1);

    timer.runNext();
    expect(pollCount).toBe(2);
    expect(timer.pendingCount()).toBe(0);
    expect(maxActiveRequests).toBe(1);

    stop();
    releases.shift()?.();
    await flushMicrotasks();
    expect(timer.pendingCount()).toBe(0);
  });

  test('invalidates an in-flight owner and lets a new runtime continue', async () => {
    const firstTimer = createTimerHarness();
    let releaseFirst: (() => void) | undefined;
    let firstOwnerActiveAfterResponse = true;
    const stopFirst = startBackgroundTaskCenterPolling(async (isOwnerActive) => {
      await new Promise<void>((resolve) => {
        releaseFirst = resolve;
      });
      firstOwnerActiveAfterResponse = isOwnerActive();
    }, { timer: firstTimer.timer });

    stopFirst();
    releaseFirst?.();
    await flushMicrotasks();

    expect(firstOwnerActiveAfterResponse).toBe(false);
    expect(firstTimer.pendingCount()).toBe(0);

    const secondTimer = createTimerHarness();
    let secondOwnerActive = false;
    const stopSecond = startBackgroundTaskCenterPolling(async (isOwnerActive) => {
      secondOwnerActive = isOwnerActive();
    }, { timer: secondTimer.timer });
    await flushMicrotasks();

    expect(secondOwnerActive).toBe(true);
    expect(secondTimer.pendingCount()).toBe(1);
    stopSecond();
  });

  test('continues polling after a best-effort request failure', async () => {
    const timer = createTimerHarness();
    let pollCount = 0;
    const stop = startBackgroundTaskCenterPolling(async () => {
      pollCount += 1;
      if (pollCount === 1) throw new Error('temporary failure');
    }, { timer: timer.timer });
    await flushMicrotasks();

    expect(timer.pendingCount()).toBe(1);
    timer.runNext();
    await flushMicrotasks();
    expect(pollCount).toBe(2);
    expect(timer.pendingCount()).toBe(1);
    stop();
  });

  test('preserves the start-to-start interval without overlapping a slow request', async () => {
    const timer = createTimerHarness();
    let currentTime = 1000;
    let releasePoll: (() => void) | undefined;
    const stop = startBackgroundTaskCenterPolling(async () => {
      await new Promise<void>((resolve) => {
        releasePoll = resolve;
      });
    }, {
      intervalMs: 2000,
      now: () => currentTime,
      timer: timer.timer,
    });

    currentTime = 2500;
    releasePoll?.();
    await flushMicrotasks();
    expect(timer.pendingDelays()).toEqual([500]);

    timer.runNext();
    currentTime = 5001;
    releasePoll?.();
    await flushMicrotasks();
    expect(timer.pendingDelays()).toEqual([0]);
    stop();
  });
});
