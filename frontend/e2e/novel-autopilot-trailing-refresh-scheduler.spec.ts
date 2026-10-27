import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import { createTrailingRefreshScheduler } from '../src/features/novel-autopilot/trailingRefreshScheduler';

const deferred = () => {
  let resolve: (() => void) | undefined;
  let reject: ((error: Error) => void) | undefined;
  const promise = new Promise<void>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return {
    promise,
    resolve: () => resolve?.(),
    reject: (error: Error) => reject?.(error),
  };
};

test.describe('novel autopilot trailing refresh scheduler', () => {
  test('keeps refresh scheduling outside the session hook', async () => {
    const [schedulerSource, sessionSource] = await Promise.all([
      readFile(new URL('../src/features/novel-autopilot/trailingRefreshScheduler.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/useNovelAutopilotRunSession.ts', import.meta.url), 'utf8'),
    ]);

    expect(schedulerSource).not.toMatch(/from ['"]react['"]/);
    expect(schedulerSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(sessionSource).toContain("from './trailingRefreshScheduler'");
    expect(sessionSource).not.toMatch(
      /refreshFlightRef|refreshPendingRef|refreshPendingIndicatorRef|const refreshLoop\b/,
    );
  });

  test('coalesces concurrent requests and runs one trailing refresh', async () => {
    const releases = [deferred(), deferred()];
    const indicators: boolean[] = [];
    const scheduler = createTrailingRefreshScheduler({
      isActive: () => true,
      runOnce: async (showRefreshing) => {
        const index = indicators.push(showRefreshing) - 1;
        await releases[index]?.promise;
      },
    });

    const first = scheduler.request(false);
    await Promise.resolve();
    const concurrent = scheduler.request(false);

    expect(concurrent).toBe(first);
    expect(indicators).toEqual([false]);

    releases[0].resolve();
    await expect.poll(() => indicators.length).toBe(2);
    releases[1].resolve();
    await first;

    expect(indicators).toEqual([false, false]);
  });

  test('ORs explicit indicators while still limiting the trailing work to one run', async () => {
    const releases = [deferred(), deferred()];
    const indicators: boolean[] = [];
    const scheduler = createTrailingRefreshScheduler({
      isActive: () => true,
      runOnce: async (showRefreshing) => {
        const index = indicators.push(showRefreshing) - 1;
        await releases[index]?.promise;
      },
    });

    const flight = scheduler.request(false);
    await Promise.resolve();
    scheduler.request(false);
    scheduler.request(true);
    scheduler.request(false);
    releases[0].resolve();

    await expect.poll(() => indicators.length).toBe(2);
    expect(indicators).toEqual([false, true]);
    releases[1].resolve();
    await flight;
  });

  test('recovers after a rejected refresh instead of retaining a stale flight', async () => {
    const failure = new Error('refresh failed');
    let attempts = 0;
    const scheduler = createTrailingRefreshScheduler({
      isActive: () => true,
      runOnce: () => {
        attempts += 1;
        return attempts === 1 ? Promise.reject(failure) : Promise.resolve();
      },
    });

    await expect(scheduler.request(false)).rejects.toBe(failure);
    await scheduler.request(true);

    expect(attempts).toBe(2);
  });

  test('reset prevents an old generation from running trailing work', async () => {
    const release = deferred();
    const indicators: boolean[] = [];
    const scheduler = createTrailingRefreshScheduler({
      isActive: () => true,
      runOnce: async (showRefreshing) => {
        indicators.push(showRefreshing);
        await release.promise;
      },
    });

    const oldFlight = scheduler.request(false);
    await Promise.resolve();
    scheduler.request(true);
    scheduler.reset();
    release.resolve();
    await oldFlight;

    expect(indicators).toEqual([false]);
  });

  test('does not start work while its owner is inactive', async () => {
    let attempts = 0;
    const scheduler = createTrailingRefreshScheduler({
      isActive: () => false,
      runOnce: async () => {
        attempts += 1;
      },
    });

    await scheduler.request(true);

    expect(attempts).toBe(0);
  });
});
