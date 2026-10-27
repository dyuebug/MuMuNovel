import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  createNovelAutopilotMutationCoordinator,
  executeNovelAutopilotMutation,
  NovelAutopilotMutationBusyError,
  NovelAutopilotMutationOwnerInactiveError,
} from '../src/features/novel-autopilot/mutationCoordinator';

test.describe('novel autopilot mutation coordinator', () => {
  test('keeps mutation lifecycle and command wiring outside the workbench hook', async () => {
    const [coordinatorSource, commandsSource, hookSource] = await Promise.all([
      readFile(new URL('../src/features/novel-autopilot/mutationCoordinator.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/commands.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/useNovelAutopilotWorkbench.ts', import.meta.url), 'utf8'),
    ]);

    expect(coordinatorSource).not.toMatch(/from ['"]react['"]/);
    expect(coordinatorSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(commandsSource).toContain("from './mutationCoordinator'");
    expect(commandsSource).toContain('createNovelAutopilotMutationCoordinator');
    expect(commandsSource.match(/mutationCoordinator\.execute\(/g)).toHaveLength(2);
    expect(hookSource).toContain("from './commands'");
    expect(hookSource).not.toMatch(/const errorMessage\b/);
    expect(hookSource).not.toMatch(/novelAutopilotApi\.(?:createRun|pauseRun|resumeRun|cancelRun|updateGuidance|submitDecision)/);
  });

  test('runs the active success lifecycle in order and returns the operation result', async () => {
    const events: string[] = [];
    const result = await executeNovelAutopilotMutation({
      operation: async () => {
        events.push('operation');
        return { runId: 'run-1' };
      },
      fallbackErrorMessage: 'fallback',
      isActive: () => true,
      onStarted: () => events.push('started'),
      onSucceeded: ({ runId }) => events.push(`succeeded:${runId}`),
      onFailed: (message) => events.push(`failed:${message}`),
      afterSuccess: async ({ runId }) => {
        events.push(`after:${runId}`);
      },
    });

    expect(result).toEqual({ runId: 'run-1' });
    expect(events).toEqual([
      'started',
      'operation',
      'succeeded:run-1',
      'after:run-1',
    ]);
  });

  test('rejects an old owner result without projecting follow-up work', async () => {
    const events: string[] = [];
    let active = true;

    const result = executeNovelAutopilotMutation({
      operation: async () => {
        active = false;
        return 'completed-by-old-project';
      },
      fallbackErrorMessage: 'fallback',
      isActive: () => active,
      onStarted: () => events.push('started'),
      onSucceeded: () => events.push('succeeded'),
      onFailed: () => events.push('failed'),
      afterSuccess: async () => events.push('after'),
    });

    await expect(result).rejects.toBeInstanceOf(NovelAutopilotMutationOwnerInactiveError);
    expect(events).toEqual(['started']);
  });

  test('does not invoke a stale command after owner switch', async () => {
    const events: string[] = [];

    const result = executeNovelAutopilotMutation({
      operation: async () => {
        events.push('operation');
        return 'completed-by-old-command';
      },
      fallbackErrorMessage: 'fallback',
      isActive: () => false,
      onStarted: () => events.push('started'),
      onSucceeded: () => events.push('succeeded'),
      onFailed: () => events.push('failed'),
      afterSuccess: async () => events.push('after'),
    });

    await expect(result).rejects.toBeInstanceOf(NovelAutopilotMutationOwnerInactiveError);
    expect(events).toEqual([]);
  });

  test('projects active failures while preserving the original rejection', async () => {
    const operationError = Object.assign(new Error('client failure'), {
      response: { data: { detail: 'backend detail' } },
    });
    const events: string[] = [];

    const result = executeNovelAutopilotMutation({
      operation: () => Promise.reject(operationError),
      fallbackErrorMessage: 'fallback',
      isActive: () => true,
      onStarted: () => events.push('started'),
      onSucceeded: () => events.push('succeeded'),
      onFailed: (message) => events.push(`failed:${message}`),
    });

    await expect(result).rejects.toBe(operationError);
    expect(events).toEqual(['started', 'failed:backend detail']);
  });

  test('does not project a stale failure after its owner becomes inactive', async () => {
    const operationError = new Error('old project failure');
    const events: string[] = [];
    let active = true;

    const result = executeNovelAutopilotMutation({
      operation: async () => {
        active = false;
        throw operationError;
      },
      fallbackErrorMessage: 'fallback',
      isActive: () => active,
      onStarted: () => events.push('started'),
      onSucceeded: () => events.push('succeeded'),
      onFailed: () => events.push('failed'),
    });

    await expect(result).rejects.toBe(operationError);
    expect(events).toEqual(['started']);
  });

  test('does not misclassify a post-success refresh error as a mutation failure', async () => {
    const refreshError = new Error('refresh failed');
    const events: string[] = [];

    const result = executeNovelAutopilotMutation({
      operation: async () => 'committed',
      fallbackErrorMessage: 'fallback',
      isActive: () => true,
      onStarted: () => events.push('started'),
      onSucceeded: () => events.push('succeeded'),
      onFailed: (message) => events.push(`failed:${message}`),
      afterSuccess: () => Promise.reject(refreshError),
    });

    await expect(result).rejects.toBe(refreshError);
    expect(events).toEqual(['started', 'succeeded']);
  });

  test('allows only one mutation in flight and releases ownership after success', async () => {
    const coordinator = createNovelAutopilotMutationCoordinator();
    let releaseFirst: (() => void) | undefined;
    const firstFlight = new Promise<void>((resolve) => {
      releaseFirst = resolve;
    });
    const operations: string[] = [];
    const options = (name: string, wait?: Promise<void>) => ({
      operation: async () => {
        operations.push(name);
        await wait;
        return name;
      },
      fallbackErrorMessage: 'fallback',
      isActive: () => true,
      onStarted: () => undefined,
      onSucceeded: () => undefined,
      onFailed: () => undefined,
    });

    const first = coordinator.execute(options('pause', firstFlight));
    expect(coordinator.isInFlight()).toBe(true);
    await expect(coordinator.execute(options('cancel')))
      .rejects.toBeInstanceOf(NovelAutopilotMutationBusyError);
    expect(operations).toEqual(['pause']);

    releaseFirst?.();
    await expect(first).resolves.toBe('pause');
    expect(coordinator.isInFlight()).toBe(false);
    await expect(coordinator.execute(options('cancel'))).resolves.toBe('cancel');
    expect(operations).toEqual(['pause', 'cancel']);
  });

  test('releases single-flight ownership after an operation failure', async () => {
    const coordinator = createNovelAutopilotMutationCoordinator();
    const failure = new Error('pause failed');
    const baseOptions = {
      fallbackErrorMessage: 'fallback',
      isActive: () => true,
      onStarted: () => undefined,
      onSucceeded: () => undefined,
      onFailed: () => undefined,
    };

    await expect(coordinator.execute({
      ...baseOptions,
      operation: () => Promise.reject(failure),
    })).rejects.toBe(failure);
    expect(coordinator.isInFlight()).toBe(false);
    await expect(coordinator.execute({
      ...baseOptions,
      operation: async () => 'retry succeeded',
    })).resolves.toBe('retry succeeded');
  });

  test('releases single-flight ownership when the owner expires after commit', async () => {
    const coordinator = createNovelAutopilotMutationCoordinator();
    let active = true;
    const baseOptions = {
      fallbackErrorMessage: 'fallback',
      isActive: () => active,
      onStarted: () => undefined,
      onSucceeded: () => undefined,
      onFailed: () => undefined,
    };

    await expect(coordinator.execute({
      ...baseOptions,
      operation: async () => {
        active = false;
        return 'committed for old owner';
      },
    })).rejects.toBeInstanceOf(NovelAutopilotMutationOwnerInactiveError);
    expect(coordinator.isInFlight()).toBe(false);

    active = true;
    await expect(coordinator.execute({
      ...baseOptions,
      operation: async () => 'new owner command',
    })).resolves.toBe('new owner command');
  });

  test('releases mutation ownership before awaiting post-success refresh', async () => {
    const coordinator = createNovelAutopilotMutationCoordinator();
    let releaseRefresh: (() => void) | undefined;
    const refreshFlight = new Promise<void>((resolve) => {
      releaseRefresh = resolve;
    });
    const operations: string[] = [];
    const first = coordinator.execute({
      operation: async () => {
        operations.push('pause');
        return 'pause';
      },
      fallbackErrorMessage: 'fallback',
      isActive: () => true,
      onStarted: () => undefined,
      onSucceeded: () => undefined,
      onFailed: () => undefined,
      afterSuccess: () => refreshFlight,
    });

    await expect.poll(() => coordinator.isInFlight()).toBe(false);
    await expect(coordinator.execute({
      operation: async () => {
        operations.push('cancel');
        return 'cancel';
      },
      fallbackErrorMessage: 'fallback',
      isActive: () => true,
      onStarted: () => undefined,
      onSucceeded: () => undefined,
      onFailed: () => undefined,
    })).resolves.toBe('cancel');

    releaseRefresh?.();
    await expect(first).resolves.toBe('pause');
    expect(operations).toEqual(['pause', 'cancel']);
  });

});
