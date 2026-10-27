import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import { startNovelAutopilotPolling } from '../src/features/novel-autopilot/pollingRuntime';
import type { SerialPollingTimer } from '../src/utils/serialPolling';

const flushMicrotasks = async () => {
  for (let index = 0; index < 6; index += 1) {
    await Promise.resolve();
  }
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
    pendingCount: () => callbacks.size,
    nextDelay: () => callbacks.values().next().value?.delayMs,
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

test.describe('novel autopilot polling runtime', () => {
  test('keeps polling infrastructure outside the session hook', async () => {
    const [runtimeSource, sessionSource] = await Promise.all([
      readFile(new URL('../src/features/novel-autopilot/pollingRuntime.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/useNovelAutopilotRunSession.ts', import.meta.url), 'utf8'),
    ]);

    expect(runtimeSource).not.toMatch(/from ['"]react['"]/);
    expect(runtimeSource).toContain("from '../../utils/serialPolling'");
    expect(sessionSource).toContain("from './pollingRuntime'");
    expect(sessionSource).not.toMatch(/(?:window\.)?(?:setInterval|clearInterval)\s*\(/);
  });

  test('delays the first poll by one interval and never overlaps a slow refresh', async () => {
    const timer = createTimerHarness();
    const releases: Array<() => void> = [];
    let refreshCalls = 0;
    const stop = startNovelAutopilotPolling(
      async () => {
        refreshCalls += 1;
        await new Promise<void>((resolve) => releases.push(resolve));
      },
      { intervalMs: 2_000, timer: timer.timer },
    );

    expect(refreshCalls).toBe(0);
    expect(timer.nextDelay()).toBe(2_000);
    timer.runNext();
    expect(refreshCalls).toBe(1);
    expect(timer.pendingCount()).toBe(0);

    releases.shift()?.();
    await flushMicrotasks();
    expect(timer.pendingCount()).toBe(1);
    stop();
  });

  test('invalidates the owner immediately and does not schedule after an in-flight refresh', async () => {
    const timer = createTimerHarness();
    let release: (() => void) | undefined;
    const ownerStates: boolean[] = [];
    const stop = startNovelAutopilotPolling(
      async (isOwnerActive) => {
        ownerStates.push(isOwnerActive());
        await new Promise<void>((resolve) => {
          release = resolve;
        });
        ownerStates.push(isOwnerActive());
      },
      { intervalMs: 10, timer: timer.timer },
    );

    timer.runNext();
    stop();
    release?.();
    await flushMicrotasks();

    expect(ownerStates).toEqual([true, false]);
    expect(timer.pendingCount()).toBe(0);
  });

  test('reports a refresh failure and keeps the next interval available', async () => {
    const timer = createTimerHarness();
    const errors: unknown[] = [];
    let refreshCalls = 0;
    const stop = startNovelAutopilotPolling(
      async () => {
        refreshCalls += 1;
        throw new Error('temporary refresh failure');
      },
      {
        intervalMs: 10,
        timer: timer.timer,
        onError: (error) => errors.push(error),
      },
    );

    timer.runNext();
    await flushMicrotasks();
    expect(refreshCalls).toBe(1);
    expect(errors).toEqual([new Error('temporary refresh failure')]);
    expect(timer.pendingCount()).toBe(1);
    stop();
  });
});
