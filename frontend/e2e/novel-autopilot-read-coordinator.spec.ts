import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import { createLatestRequestFence } from '../src/features/novel-autopilot/latestRequestFence';
import { executeNovelAutopilotRead } from '../src/features/novel-autopilot/readCoordinator';

const createOptions = <TResult>(overrides: Partial<Parameters<
  typeof executeNovelAutopilotRead<TResult>
>[0]> = {}) => ({
  requestFence: createLatestRequestFence(),
  isOwnerActive: () => true,
  operation: async () => 'result' as TResult,
  fallbackErrorMessage: 'fallback',
  isCancelledError: () => false,
  onSucceeded: () => undefined,
  onFailed: () => undefined,
  ...overrides,
});

test.describe('novel autopilot read coordinator', () => {
  test('keeps read lifecycle coordination outside the session hook', async () => {
    const [coordinatorSource, sessionSource] = await Promise.all([
      readFile(new URL(
        '../src/features/novel-autopilot/readCoordinator.ts',
        import.meta.url,
      ), 'utf8'),
      readFile(new URL(
        '../src/features/novel-autopilot/useNovelAutopilotRunSession.ts',
        import.meta.url,
      ), 'utf8'),
    ]);

    expect(coordinatorSource).not.toMatch(/from ['"]react['"]/);
    expect(coordinatorSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(sessionSource).toContain("from './readCoordinator'");
    expect(sessionSource.match(/executeNovelAutopilotRead\(/g)).toHaveLength(2);
    expect(sessionSource).not.toMatch(/request\.isCurrent\(\)|catch \(error: unknown\)/);
  });

  test('runs active success hooks in order and returns no data ownership to the caller', async () => {
    const events: string[] = [];
    const result = await executeNovelAutopilotRead(createOptions<string>({
      operation: async () => {
        events.push('operation');
        return 'snapshot';
      },
      onStarted: () => events.push('started'),
      onSucceeded: (value) => events.push(`succeeded:${value}`),
      afterSuccess: async (value) => events.push(`after:${value}`),
    }));

    expect(result).toBeUndefined();
    expect(events).toEqual([
      'started',
      'operation',
      'succeeded:snapshot',
      'after:snapshot',
    ]);
  });

  test('does not start an inactive owner read', async () => {
    const events: string[] = [];
    await executeNovelAutopilotRead(createOptions({
      isOwnerActive: () => false,
      operation: async () => events.push('operation'),
      onStarted: () => events.push('started'),
      onSucceeded: () => events.push('succeeded'),
    }));

    expect(events).toEqual([]);
  });

  test('drops success and shared-data synchronization after owner invalidation', async () => {
    const fence = createLatestRequestFence();
    const events: string[] = [];
    const read = executeNovelAutopilotRead(createOptions({
      requestFence: fence,
      operation: async () => {
        events.push('operation');
        fence.invalidate();
        return 'stale';
      },
      onSucceeded: () => events.push('succeeded'),
      afterSuccess: async () => events.push('after'),
    }));

    await read;
    expect(events).toEqual(['operation']);
  });

  test('does not synchronize shared data when success projection invalidates the read', async () => {
    const fence = createLatestRequestFence();
    const events: string[] = [];
    await executeNovelAutopilotRead(createOptions({
      requestFence: fence,
      onSucceeded: () => {
        events.push('succeeded');
        fence.invalidate();
      },
      afterSuccess: async () => events.push('after'),
    }));

    expect(events).toEqual(['succeeded']);
  });

  test('silences cancellation but projects an active non-cancellation failure', async () => {
    const cancelled = new Error('cancelled');
    const failed = new Error('network failed');
    const errors: string[] = [];

    await executeNovelAutopilotRead(createOptions({
      operation: async () => { throw cancelled; },
      isCancelledError: (error) => error === cancelled,
      onFailed: (message) => errors.push(message),
    }));
    await executeNovelAutopilotRead(createOptions({
      operation: async () => { throw failed; },
      onFailed: (message) => errors.push(message),
    }));

    expect(errors).toEqual(['network failed']);
  });

  test('does not project a failure after the owner becomes stale', async () => {
    const fence = createLatestRequestFence();
    const errors: string[] = [];
    await executeNovelAutopilotRead(createOptions({
      requestFence: fence,
      operation: async () => {
        fence.invalidate();
        throw new Error('old project failure');
      },
      onFailed: (message) => errors.push(message),
    }));

    expect(errors).toEqual([]);
  });

  test('does not misclassify a post-success side-effect error as a read failure', async () => {
    const sideEffectError = new Error('shared-data programming failure');
    const events: string[] = [];
    const read = executeNovelAutopilotRead(createOptions({
      onSucceeded: () => events.push('succeeded'),
      afterSuccess: async () => { throw sideEffectError; },
      onFailed: () => events.push('failed'),
    }));

    await expect(read).rejects.toBe(sideEffectError);
    expect(events).toEqual(['succeeded']);
  });
});
