import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  applyRecoverableTaskSyncSnapshot,
  buildRecoverableTaskPruneOperations,
  createRecoverableTaskSyncCoordinator,
  type RecoverableTaskSyncSnapshot,
} from '../src/features/background-tasks/recoverableTaskSyncCoordinator';

const snapshot = (
  backgroundAuthoritative = true,
  chapterBatchAuthoritative = true,
): RecoverableTaskSyncSnapshot => ({
  background: {
    activeTaskIds: ['background-1'],
    authoritative: backgroundAuthoritative,
  },
  chapterBatch: {
    activeTaskIds: ['chapter-1'],
    authoritative: chapterBatchAuthoritative,
  },
});

test.describe('recoverable task sync coordinator', () => {
  test('keeps periodic scheduling in the shared serial polling runtime', async () => {
    const source = await readFile(
      new URL('../src/features/background-tasks/hooks/useRecoverableTaskSync.ts', import.meta.url),
      'utf8',
    );

    expect(source).toContain("from '../../../utils/serialPolling'");
    expect(source).not.toMatch(/(?:window\.)?(?:setInterval|clearInterval)\s*\(/);
    expect(source).toContain('onError: reportSyncError');
  });

  test('deduplicates the request but lets a replacement owner project the snapshot', async () => {
    let requestCount = 0;
    let releaseSnapshot: ((value: RecoverableTaskSyncSnapshot) => void) | undefined;
    const pendingSnapshot = new Promise<RecoverableTaskSyncSnapshot>((resolve) => {
      releaseSnapshot = resolve;
    });
    const coordinator = createRecoverableTaskSyncCoordinator(() => {
      requestCount += 1;
      return pendingSnapshot;
    });
    let firstOwnerActive = true;
    const projections: string[] = [];
    const first = coordinator.sync({
      ownerId: Symbol('first-owner'),
      startIfIdle: true,
      isOwnerActive: () => firstOwnerActive,
      applySnapshot: () => projections.push('first'),
    });
    firstOwnerActive = false;
    const second = coordinator.sync({
      ownerId: Symbol('second-owner'),
      startIfIdle: false,
      isOwnerActive: () => true,
      applySnapshot: () => projections.push('second'),
    });

    releaseSnapshot?.(snapshot());
    await Promise.all([first, second]);

    expect(requestCount).toBe(1);
    expect(projections).toEqual(['second']);
  });

  test('projects one shared flight at most once for the same owner', async () => {
    const coordinator = createRecoverableTaskSyncCoordinator(async () => snapshot());
    const ownerId = Symbol('owner');
    let projections = 0;
    const invocation = {
      ownerId,
      startIfIdle: true,
      isOwnerActive: () => true,
      applySnapshot: () => {
        projections += 1;
      },
    };

    await Promise.all([
      coordinator.sync(invocation),
      coordinator.sync(invocation),
    ]);

    expect(projections).toBe(1);
  });

  test('uses one global prune only when both sources are authoritative', () => {
    expect(buildRecoverableTaskPruneOperations(snapshot())).toEqual([{
      activeTaskIds: ['background-1', 'chapter-1'],
    }]);
  });

  test('limits pruning to the authoritative source after a partial failure', () => {
    expect(buildRecoverableTaskPruneOperations(snapshot(true, false))).toEqual([{
      activeTaskIds: ['background-1'],
      scope: 'background',
    }]);
    expect(buildRecoverableTaskPruneOperations(snapshot(false, true))).toEqual([{
      activeTaskIds: ['chapter-1'],
      scope: 'chapter_batch',
    }]);
    expect(buildRecoverableTaskPruneOperations(snapshot(false, false))).toEqual([]);
  });

  test('applies the computed scope without mutating the snapshot', () => {
    const source = snapshot(false, true);
    const operations: Array<{ ids: string[]; scope?: string }> = [];

    applyRecoverableTaskSyncSnapshot(source, (ids, scope) => {
      operations.push({ ids, scope });
    });

    expect(operations).toEqual([{ ids: ['chapter-1'], scope: 'chapter_batch' }]);
    expect(source).toEqual(snapshot(false, true));
  });

  test('releases a failed flight so a later synchronization can retry', async () => {
    let requestCount = 0;
    const coordinator = createRecoverableTaskSyncCoordinator(async () => {
      requestCount += 1;
      if (requestCount === 1) {
        throw new Error('temporary failure');
      }
      return snapshot();
    });

    await expect(coordinator.sync({
      ownerId: Symbol('first'),
      startIfIdle: true,
      isOwnerActive: () => true,
      applySnapshot: () => undefined,
    })).rejects.toThrow('temporary failure');

    const projections: RecoverableTaskSyncSnapshot[] = [];
    await coordinator.sync({
      ownerId: Symbol('second'),
      startIfIdle: true,
      isOwnerActive: () => true,
      applySnapshot: (value) => projections.push(value),
    });

    expect(requestCount).toBe(2);
    expect(projections).toEqual([snapshot()]);
  });
});
