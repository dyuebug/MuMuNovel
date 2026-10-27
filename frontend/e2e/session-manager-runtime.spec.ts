import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  createSessionManagerRuntime,
  type SessionManagerRuntimePort,
  type SessionRefreshResult,
} from '../src/utils/sessionManagerRuntime';
import type { SerialPollingTimer } from '../src/utils/serialPolling';

const flush = async () => {
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
};

const createTimerHarness = () => {
  let nextHandle = 1;
  const timers = new Map<number, () => void>();
  const timer: SerialPollingTimer = {
    setTimeout: (callback) => {
      const handle = nextHandle++;
      timers.set(handle, callback);
      return handle;
    },
    clearTimeout: (handle) => {
      timers.delete(handle);
    },
  };
  return {
    timer,
    pendingCount: () => timers.size,
    runNext: () => {
      const entry = timers.entries().next().value as [number, () => void] | undefined;
      if (!entry) throw new Error('No scheduled session check');
      timers.delete(entry[0]);
      entry[1]();
    },
  };
};

const buildHarness = (
  refreshSession: () => Promise<SessionRefreshResult>,
) => {
  const timer = createTimerHarness();
  let now = 1_000_000;
  let expireAt: number | null = now + 20 * 60_000;
  const events: string[] = [];
  const port: SessionManagerRuntimePort = {
    timer: timer.timer,
    now: () => now,
    getSessionExpireTime: () => expireAt,
    refreshSession,
    onMonitoringStarted: () => events.push('started'),
    onMonitoringStopped: () => events.push('stopped'),
    onWarning: () => events.push('warning'),
    onRefreshSucceeded: () => events.push('refreshed'),
    onExpired: () => {
      events.push('expired');
    },
  };
  return {
    runtime: createSessionManagerRuntime(port),
    timer,
    events,
    setNow: (value: number) => {
      now = value;
    },
    setExpireAt: (value: number | null) => {
      expireAt = value;
    },
  };
};

const refreshedSession = (): SessionRefreshResult => ({
  remaining_minutes: 60,
});

test.describe('session manager runtime', () => {
  test('keeps browser infrastructure in the adapter and serial polling in the runtime', async () => {
    const adapterSource = await readFile(
      new URL('../src/utils/sessionManager.ts', import.meta.url),
      'utf8',
    );
    const runtimeSource = await readFile(
      new URL('../src/utils/sessionManagerRuntime.ts', import.meta.url),
      'utf8',
    );
    const userMenuSource = await readFile(
      new URL('../src/components/UserMenu.tsx', import.meta.url),
      'utf8',
    );

    expect(adapterSource).toContain("from './sessionManagerRuntime'");
    expect(adapterSource).not.toMatch(/(?:window\.)?(?:setInterval|clearInterval)\s*\(/);
    expect(adapterSource).not.toContain('activityTimeout');
    expect(runtimeSource).toContain("from './serialPolling'");
    expect(runtimeSource).not.toMatch(/\b(?:window|document)\./);
    expect(userMenuSource).toContain("from '../utils/sessionManager'");
    expect(userMenuSource).toMatch(/sessionManager\.stop\(\);\s*try \{\s*await authApi\.logout\(\);/);
    expect(userMenuSource).toMatch(/catch \(error\) \{\s*if \(!isRequestActive[^}]+return;\s*}\s*sessionManager\.start\(\);/);
  });

  test('starts once and keeps one scheduled check across repeated start calls', async () => {
    const harness = buildHarness(async () => refreshedSession());

    expect(harness.runtime.start()).toBe(true);
    expect(harness.runtime.start()).toBe(false);
    await flush();

    expect(harness.events).toEqual(['started', 'refreshed']);
    expect(harness.timer.pendingCount()).toBe(1);
    harness.runtime.stop();
    expect(harness.events).toEqual(['started', 'refreshed', 'stopped']);
    expect(harness.timer.pendingCount()).toBe(0);
  });

  test('shares one slow refresh between automatic and manual callers', async () => {
    let releaseRefresh: ((value: SessionRefreshResult) => void) | undefined;
    let refreshRequests = 0;
    const harness = buildHarness(async () => {
      refreshRequests += 1;
      return new Promise((resolve) => {
        releaseRefresh = resolve;
      });
    });

    harness.runtime.start();
    const manualRefresh = harness.runtime.manualRefresh();
    await flush();

    expect(refreshRequests).toBe(1);
    expect(harness.timer.pendingCount()).toBe(0);
    releaseRefresh?.(refreshedSession());
    await expect(manualRefresh).resolves.toBe(true);
    await flush();

    expect(harness.events).toEqual(['started', 'refreshed']);
    expect(harness.timer.pendingCount()).toBe(1);
    harness.runtime.stop();
  });

  test('ignores an old refresh failure after stop and restart', async () => {
    let rejectOldRefresh: ((error: Error) => void) | undefined;
    let refreshRequests = 0;
    const harness = buildHarness(async () => {
      refreshRequests += 1;
      if (refreshRequests === 1) {
        return new Promise((_, reject) => {
          rejectOldRefresh = reject;
        });
      }
      return refreshedSession();
    });

    harness.runtime.start();
    await flush();
    harness.runtime.stop();
    harness.setExpireAt(1_000_000 + 60 * 60_000);
    harness.runtime.start();
    rejectOldRefresh?.(new Error('stale refresh failed'));
    await flush();

    expect(harness.runtime.isActive()).toBe(true);
    expect(harness.events).toEqual(['started', 'stopped', 'started']);
    harness.runtime.stop();
  });

  test('returns false for a failed manual refresh and expires the current owner once', async () => {
    const harness = buildHarness(async () => {
      throw new Error('refresh denied');
    });

    const result = await harness.runtime.manualRefresh();
    await flush();

    expect(result).toBe(false);
    expect(harness.events).toEqual(['expired']);
    expect(harness.runtime.isActive()).toBe(false);
  });

  test('keeps expiration handling intact when lifecycle observers throw', async () => {
    const timer = createTimerHarness();
    let expired = 0;
    const runtime = createSessionManagerRuntime({
      timer: timer.timer,
      now: () => 1000,
      getSessionExpireTime: () => 2000,
      refreshSession: async () => {
        throw new Error('refresh denied');
      },
      onMonitoringStarted: () => {
        throw new Error('start observer failed');
      },
      onMonitoringStopped: () => {
        throw new Error('stop observer failed');
      },
      onWarning: () => undefined,
      onRefreshSucceeded: () => undefined,
      onExpired: () => {
        expired += 1;
      },
    });

    expect(runtime.start()).toBe(true);
    await flush();

    expect(runtime.isActive()).toBe(false);
    expect(expired).toBe(1);
    expect(timer.pendingCount()).toBe(0);
  });

  test('refreshes only while activity remains inside the configured window', async () => {
    let refreshRequests = 0;
    const timer = createTimerHarness();
    let now = 1_000;
    const runtime = createSessionManagerRuntime({
      timer: timer.timer,
      now: () => now,
      getSessionExpireTime: () => now + 500,
      refreshSession: async () => {
        refreshRequests += 1;
        return refreshedSession();
      },
      onMonitoringStarted: () => undefined,
      onMonitoringStopped: () => undefined,
      onWarning: () => undefined,
      onRefreshSucceeded: () => undefined,
      onExpired: () => undefined,
    }, {
      checkIntervalMs: 100,
      refreshThresholdMs: 1000,
      activityTimeoutMs: 50,
      warningThresholdMs: 0,
    });

    runtime.start();
    await flush();
    expect(refreshRequests).toBe(1);

    now += 100;
    timer.runNext();
    await flush();
    expect(refreshRequests).toBe(1);

    runtime.markActivity();
    timer.runNext();
    await flush();
    expect(refreshRequests).toBe(2);
    runtime.stop();
  });
});
