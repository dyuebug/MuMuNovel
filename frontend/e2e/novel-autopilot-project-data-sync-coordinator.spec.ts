import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  createAutopilotProjectDataSyncCoordinator,
  type AutopilotProjectDataSyncOperations,
} from '../src/features/novel-autopilot/projectDataSyncCoordinator';
import type {
  NovelAutopilotHumanDecisionEvent,
  NovelAutopilotStepRun,
} from '../src/features/novel-autopilot/types';
import type { AutopilotProjectDataRevision } from '../src/features/novel-autopilot/projectDataRevision';

const emptySteps: NovelAutopilotStepRun[] = [];
const emptyDecisions: NovelAutopilotHumanDecisionEvent[] = [];
const createRevision = (
  key: string,
  sourceFingerprints: AutopilotProjectDataRevision['sourceFingerprints'] = {
    project: `project:${key}`,
  },
): AutopilotProjectDataRevision => ({
  key,
  sources: Object.keys(sourceFingerprints) as AutopilotProjectDataRevision['sources'],
  sourceFingerprints,
});

const createOperations = (
  overrides: Partial<AutopilotProjectDataSyncOperations> = {},
) => ({
  buildRevision: () => createRevision('revision-1'),
  refresh: async () => undefined,
  isActive: () => true,
  onSynchronized: () => undefined,
  onError: () => undefined,
  ...overrides,
});

test.describe('novel autopilot project-data sync coordinator', () => {
  test('keeps revision ownership and retry policy outside the session hook', async () => {
    const [coordinatorSource, sessionSource] = await Promise.all([
      readFile(new URL(
        '../src/features/novel-autopilot/projectDataSyncCoordinator.ts',
        import.meta.url,
      ), 'utf8'),
      readFile(new URL(
        '../src/features/novel-autopilot/useNovelAutopilotRunSession.ts',
        import.meta.url,
      ), 'utf8'),
    ]);

    expect(coordinatorSource).not.toMatch(/from ['"]react['"]/);
    expect(coordinatorSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(sessionSource).toContain("from './projectDataSyncCoordinator'");
    expect(sessionSource).not.toMatch(/projectDataRevisionRef|refreshProjectDataIfChanged/);
  });

  test('skips empty revisions, inactive owners, and an already completed revision', async () => {
    const revisions: Array<AutopilotProjectDataRevision | null> = [
      null,
      createRevision('revision-1'),
      createRevision('revision-1'),
    ];
    const refreshed: string[] = [];
    let revisionBuilds = 0;
    let active = true;
    const coordinator = createAutopilotProjectDataSyncCoordinator('project-1', createOperations({
      buildRevision: () => {
        revisionBuilds += 1;
        return revisions.shift() ?? null;
      },
      refresh: async (projectId, revision) => {
        refreshed.push(`${projectId}:${revision.key}`);
      },
      isActive: () => active,
    }));

    await coordinator.synchronize(emptySteps, emptyDecisions);
    active = false;
    await coordinator.synchronize(emptySteps, emptyDecisions);
    active = true;
    await coordinator.synchronize(emptySteps, emptyDecisions);
    await coordinator.synchronize(emptySteps, emptyDecisions);

    expect(refreshed).toEqual(['project-1:revision-1']);
    expect(revisionBuilds).toBe(3);
  });

  test('retries the same revision after a refresh failure without rejecting the caller', async () => {
    const refreshError = new Error('temporary shared-data failure');
    const errors: unknown[] = [];
    let synchronized = 0;
    let attempts = 0;
    const coordinator = createAutopilotProjectDataSyncCoordinator('project-1', createOperations({
      refresh: async () => {
        attempts += 1;
        if (attempts === 1) {
          throw refreshError;
        }
      },
      onSynchronized: () => {
        synchronized += 1;
      },
      onError: (error) => errors.push(error),
    }));

    await expect(coordinator.synchronize(emptySteps, emptyDecisions)).resolves.toBeUndefined();
    await expect(coordinator.synchronize(emptySteps, emptyDecisions)).resolves.toBeUndefined();
    await coordinator.synchronize(emptySteps, emptyDecisions);

    expect(attempts).toBe(2);
    expect(synchronized).toBe(1);
    expect(errors).toEqual([refreshError]);
  });

  test('coalesces concurrent synchronization requests for the same revision', async () => {
    let refreshStarted = false;
    let releaseRefresh: (() => void) | undefined;
    const refreshFlight = new Promise<void>((resolve) => {
      releaseRefresh = resolve;
    });
    let attempts = 0;
    const coordinator = createAutopilotProjectDataSyncCoordinator('project-1', createOperations({
      refresh: async () => {
        attempts += 1;
        refreshStarted = true;
        await refreshFlight;
      },
    }));

    const first = coordinator.synchronize(emptySteps, emptyDecisions);
    expect(refreshStarted).toBe(true);
    const second = coordinator.synchronize(emptySteps, emptyDecisions);
    releaseRefresh?.();

    await Promise.all([first, second]);
    expect(attempts).toBe(1);
  });

  test('refreshes only data sources changed since the last successful revision', async () => {
    const revisions = [
      createRevision('revision-1', {
        project: 'project-1',
        careers: 'careers-1',
        chapters: 'chapters-1',
      }),
      createRevision('revision-2', {
        project: 'project-1',
        careers: 'careers-1',
        chapters: 'chapters-2',
      }),
    ];
    const refreshedSources: Array<readonly string[]> = [];
    const coordinator = createAutopilotProjectDataSyncCoordinator('project-1', createOperations({
      buildRevision: () => revisions.shift() ?? revisions[0] ?? null,
      refresh: async (_projectId, revision) => {
        refreshedSources.push(revision.sources);
      },
    }));

    await coordinator.synchronize(emptySteps, emptyDecisions);
    await coordinator.synchronize(emptySteps, emptyDecisions);

    expect(refreshedSources).toEqual([
      ['project', 'careers', 'chapters'],
      ['chapters'],
    ]);
  });

  test('does not commit or report an in-flight result after reset', async () => {
    const errors: unknown[] = [];
    const refreshed: string[] = [];
    let synchronized = 0;
    let refreshAttempts = 0;
    let release: ((error?: Error) => void) | undefined;
    const flight = new Promise<void>((resolve, reject) => {
      release = (error) => (error ? reject(error) : resolve());
    });
    const coordinator = createAutopilotProjectDataSyncCoordinator('project-1', createOperations({
      refresh: async (_projectId, revision) => {
        refreshed.push(revision.key);
        refreshAttempts += 1;
        if (refreshAttempts === 1) {
          await flight;
        }
      },
      onSynchronized: () => {
        synchronized += 1;
      },
      onError: (error) => errors.push(error),
    }));

    const stale = coordinator.synchronize(emptySteps, emptyDecisions);
    coordinator.reset();
    release?.(new Error('stale failure'));
    await stale;
    await coordinator.synchronize(emptySteps, emptyDecisions);

    expect(refreshed).toEqual(['revision-1', 'revision-1']);
    expect(synchronized).toBe(1);
    expect(errors).toEqual([]);
  });

  test('only the latest concurrent revision can become completed', async () => {
    const revisions = [
      createRevision('revision-1'),
      createRevision('revision-2'),
      createRevision('revision-1'),
      createRevision('revision-1'),
    ];
    const releases = new Map<string, () => void>();
    const refreshed: string[] = [];
    const coordinator = createAutopilotProjectDataSyncCoordinator('project-1', createOperations({
      buildRevision: () => revisions.shift() ?? createRevision('revision-1'),
      refresh: async (_projectId, revision) => {
        refreshed.push(revision.key);
        await new Promise<void>((resolve) => {
          releases.set(revision.key, resolve);
        });
      },
    }));

    const first = coordinator.synchronize(emptySteps, emptyDecisions);
    const second = coordinator.synchronize(emptySteps, emptyDecisions);
    releases.get('revision-1')?.();
    await first;
    releases.get('revision-2')?.();
    await second;
    const third = coordinator.synchronize(emptySteps, emptyDecisions);
    releases.get('revision-1')?.();
    await third;
    await coordinator.synchronize(emptySteps, emptyDecisions);

    expect(refreshed).toEqual(['revision-1', 'revision-2', 'revision-1']);
  });
});
