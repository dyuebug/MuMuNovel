import { expect, test } from '@playwright/test';

import {
  startSerialPolling,
  type SerialPollingTimer,
} from '../src/utils/serialPolling';

const flushMicrotasks = async () => {
  await Promise.resolve();
  await Promise.resolve();
};

const createTimerHarness = () => {
  let nextTimerId = 0;
  const callbacks = new Map<number, { callback: () => void; delayMs: number }>();
  const timer: SerialPollingTimer = {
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

test.describe('serial polling', () => {
  test('keeps one request in flight and compensates the interval for elapsed time', async () => {
    const timer = createTimerHarness();
    const releases: Array<() => void> = [];
    let currentTime = 1000;
    let activeRequests = 0;
    let maxActiveRequests = 0;
    const stop = startSerialPolling(async () => {
      activeRequests += 1;
      maxActiveRequests = Math.max(maxActiveRequests, activeRequests);
      await new Promise<void>((resolve) => releases.push(resolve));
      activeRequests -= 1;
    }, {
      intervalMs: 2000,
      now: () => currentTime,
      timer: timer.timer,
    });

    expect(timer.pendingDelays()).toEqual([]);
    currentTime = 2500;
    releases.shift()?.();
    await flushMicrotasks();
    expect(timer.pendingDelays()).toEqual([500]);

    timer.runNext();
    currentTime = 5001;
    releases.shift()?.();
    await flushMicrotasks();
    expect(timer.pendingDelays()).toEqual([0]);
    expect(maxActiveRequests).toBe(1);
    stop();
  });

  test('invalidates the owner before an in-flight request resolves', async () => {
    const timer = createTimerHarness();
    let release: (() => void) | undefined;
    let activeAfterResponse = true;
    const stop = startSerialPolling(async (isOwnerActive) => {
      await new Promise<void>((resolve) => {
        release = resolve;
      });
      activeAfterResponse = isOwnerActive();
    }, { intervalMs: 1000, timer: timer.timer });

    stop();
    release?.();
    await flushMicrotasks();

    expect(activeAfterResponse).toBe(false);
    expect(timer.pendingDelays()).toEqual([]);
  });

  test('reports a poll error and continues with the next interval', async () => {
    const timer = createTimerHarness();
    const errors: unknown[] = [];
    let calls = 0;
    const stop = startSerialPolling(async () => {
      calls += 1;
      if (calls === 1) throw new Error('temporary failure');
    }, {
      intervalMs: 1000,
      now: () => 0,
      timer: timer.timer,
      onError: (error) => errors.push(error),
    });
    await flushMicrotasks();

    expect(errors).toHaveLength(1);
    expect(timer.pendingDelays()).toEqual([1000]);
    timer.runNext();
    await flushMicrotasks();
    expect(calls).toBe(2);
    stop();
  });

  test('supports a fixed delay measured from poll completion', async () => {
    const timer = createTimerHarness();
    let currentTime = 1000;
    let release: (() => void) | undefined;
    const stop = startSerialPolling(async () => {
      await new Promise<void>((resolve) => {
        release = resolve;
      });
    }, {
      intervalMs: 1500,
      scheduleMode: 'fixed-delay',
      now: () => currentTime,
      timer: timer.timer,
    });

    currentTime = 4000;
    release?.();
    await flushMicrotasks();

    expect(timer.pendingDelays()).toEqual([1500]);
    stop();
  });

  test('stops when the error observer throws', async () => {
    const timer = createTimerHarness();
    let calls = 0;
    startSerialPolling(async () => {
      calls += 1;
      throw new Error('poll failed');
    }, {
      intervalMs: 1000,
      timer: timer.timer,
      onError: () => {
        throw new Error('observer failed');
      },
    });
    await flushMicrotasks();

    expect(calls).toBe(1);
    expect(timer.pendingDelays()).toEqual([]);
  });

  test('supports delaying the initial poll', async () => {
    const timer = createTimerHarness();
    let calls = 0;
    const stop = startSerialPolling(async () => {
      calls += 1;
    }, {
      intervalMs: 1000,
      initialDelayMs: 250,
      timer: timer.timer,
    });

    expect(calls).toBe(0);
    expect(timer.pendingDelays()).toEqual([250]);
    timer.runNext();
    await flushMicrotasks();
    expect(calls).toBe(1);
    stop();
  });
});
