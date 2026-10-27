import { expect, test } from '@playwright/test';

import {
  invalidateProjectCollectionFreshness,
  isProjectCollectionFresh,
  loadProjectCollection,
  type ProjectCollectionRefreshRuntime,
  type ProjectCollectionRefreshMap,
} from '../src/features/projects/collectionRefresh';

interface CollectionItem {
  id: string;
}

const loadChapters = (
  refreshPromises: ProjectCollectionRefreshMap<CollectionItem>,
  request: (projectId: string) => Promise<CollectionItem[]>,
  force = false,
  overrides: {
    options?: { silent?: boolean; throwOnError?: boolean };
    projectId?: string;
    runtime?: ProjectCollectionRefreshRuntime;
    updateStore?: (items: CollectionItem[]) => void;
  } = {},
) => loadProjectCollection({
  projectId: overrides.projectId ?? 'project-1',
  options: {
    force,
    silent: overrides.options?.silent ?? true,
    throwOnError: overrides.options?.throwOnError ?? true,
  },
  refreshPromises,
  collection: 'chapters',
  request,
  updateStore: overrides.updateStore ?? (() => undefined),
  errorLogLabel: 'test chapter refresh failed',
  errorMessage: 'test chapter refresh failed',
  runtime: overrides.runtime,
});

test.describe('project collection refresh coordination', () => {
  test('reuses an active request when force is disabled', async () => {
    const refreshPromises: ProjectCollectionRefreshMap<CollectionItem> = new Map();
    const existingItems = [{ id: 'existing' }];
    refreshPromises.set('project-1', {
      generation: 0,
      promise: Promise.resolve(existingItems),
    });
    let requestCount = 0;

    const result = await loadChapters(refreshPromises, async () => {
      requestCount += 1;
      return [{ id: 'unexpected' }];
    });

    expect(result).toEqual(existingItems);
    expect(requestCount).toBe(0);
  });

  test('shares an active forced refresh with a non-forced page consumer', async () => {
    const refreshPromises: ProjectCollectionRefreshMap<CollectionItem> = new Map();
    let releaseRequest: (() => void) | undefined;
    const requestRelease = new Promise<void>((resolve) => {
      releaseRequest = resolve;
    });
    let requestCount = 0;
    const request = async () => {
      requestCount += 1;
      await requestRelease;
      return [{ id: 'fresh' }];
    };

    const forcedRefresh = loadChapters(refreshPromises, request, true);
    await expect.poll(() => requestCount).toBe(1);
    const pageRefresh = loadChapters(refreshPromises, request, false);

    releaseRequest?.();
    await expect(Promise.all([forcedRefresh, pageRefresh])).resolves.toEqual([
      [{ id: 'fresh' }],
      [{ id: 'fresh' }],
    ]);
    expect(requestCount).toBe(1);
  });

  test('starts its own forced request after an active request fails', async () => {
    const refreshPromises: ProjectCollectionRefreshMap<CollectionItem> = new Map();
    let rejectExisting: ((reason?: unknown) => void) | undefined;
    const existingRefresh = new Promise<CollectionItem[]>((_, reject) => {
      rejectExisting = reject;
    });
    refreshPromises.set('project-1', { generation: 0, promise: existingRefresh });
    let requestCount = 0;

    const forcedRefresh = loadChapters(refreshPromises, async () => {
      requestCount += 1;
      return [{ id: 'fresh' }];
    }, true);

    expect(requestCount).toBe(0);
    rejectExisting?.(new Error('older refresh failed'));

    await expect(forcedRefresh).resolves.toEqual([{ id: 'fresh' }]);
    expect(requestCount).toBe(1);
    expect(refreshPromises.size).toBe(0);
  });

  test('serializes forced requests waiting for the same active request', async () => {
    const refreshPromises: ProjectCollectionRefreshMap<CollectionItem> = new Map();
    let resolveExisting: ((items: CollectionItem[]) => void) | undefined;
    const existingRefresh = new Promise<CollectionItem[]>((resolve) => {
      resolveExisting = resolve;
    });
    refreshPromises.set('project-1', { generation: 0, promise: existingRefresh });

    const releases: Array<() => void> = [];
    let requestCount = 0;
    let activeRequests = 0;
    let maxActiveRequests = 0;
    const request = async () => {
      requestCount += 1;
      const requestNumber = requestCount;
      activeRequests += 1;
      maxActiveRequests = Math.max(maxActiveRequests, activeRequests);
      await new Promise<void>((resolve) => {
        releases.push(resolve);
      });
      activeRequests -= 1;
      return [{ id: `fresh-${requestNumber}` }];
    };

    const firstForcedRefresh = loadChapters(refreshPromises, request, true);
    const secondForcedRefresh = loadChapters(refreshPromises, request, true);
    resolveExisting?.([{ id: 'existing' }]);

    await expect.poll(() => requestCount).toBe(1);
    expect(maxActiveRequests).toBe(1);
    releases.shift()?.();

    await expect.poll(() => requestCount).toBe(2);
    expect(maxActiveRequests).toBe(1);
    releases.shift()?.();

    await expect(Promise.all([firstForcedRefresh, secondForcedRefresh])).resolves.toEqual([
      [{ id: 'fresh-1' }],
      [{ id: 'fresh-2' }],
    ]);
    expect(maxActiveRequests).toBe(1);
    expect(refreshPromises.size).toBe(0);
  });

  test('keeps caller error policies independent while sharing one request', async () => {
    const refreshPromises: ProjectCollectionRefreshMap<CollectionItem> = new Map();
    let rejectRequest: ((reason?: unknown) => void) | undefined;
    let requestCount = 0;
    const request = () => {
      requestCount += 1;
      return new Promise<CollectionItem[]>((_, reject) => {
        rejectRequest = reject;
      });
    };
    const loggedErrors: unknown[] = [];
    const runtime: ProjectCollectionRefreshRuntime = {
      getCurrentProjectId: () => 'project-1',
      logError: (_label, error) => loggedErrors.push(error),
      now: () => 100,
      reportError: () => undefined,
    };

    const tolerantCaller = loadChapters(refreshPromises, request, false, {
      options: { silent: true, throwOnError: false },
      runtime,
    });
    const strictCaller = loadChapters(refreshPromises, request, false, {
      options: { silent: true, throwOnError: true },
      runtime,
    });
    const failure = new Error('shared refresh failed');
    rejectRequest?.(failure);

    await expect(tolerantCaller).resolves.toEqual([]);
    await expect(strictCaller).rejects.toBe(failure);
    expect(requestCount).toBe(1);
    expect(loggedErrors).toEqual([failure, failure]);
  });

  test('does not apply or mark a late response after the active project changes', async () => {
    const refreshPromises: ProjectCollectionRefreshMap<CollectionItem> = new Map();
    let activeProjectId = 'project-1';
    let resolveRequest: ((items: CollectionItem[]) => void) | undefined;
    const request = () => new Promise<CollectionItem[]>((resolve) => {
      resolveRequest = resolve;
    });
    const appliedItems: CollectionItem[][] = [];
    const runtime: ProjectCollectionRefreshRuntime = {
      getCurrentProjectId: () => activeProjectId,
      logError: () => undefined,
      now: () => 100,
      reportError: () => undefined,
    };
    invalidateProjectCollectionFreshness('chapters', 'project-1');

    const refresh = loadChapters(refreshPromises, request, false, {
      runtime,
      updateStore: (items) => appliedItems.push(items),
    });
    activeProjectId = 'project-2';
    resolveRequest?.([{ id: 'late' }]);

    await expect(refresh).resolves.toEqual([{ id: 'late' }]);
    expect(appliedItems).toEqual([]);
    expect(isProjectCollectionFresh('chapters', 'project-1', 5000, 100)).toBe(false);
  });

  test('does not reuse or apply an invalidated response after an A-B-A project switch', async () => {
    const refreshPromises: ProjectCollectionRefreshMap<CollectionItem> = new Map();
    let activeProjectId = 'project-1';
    const requestResolvers: Array<(items: CollectionItem[]) => void> = [];
    let requestCount = 0;
    const request = () => {
      requestCount += 1;
      return new Promise<CollectionItem[]>((resolve) => {
        requestResolvers.push(resolve);
      });
    };
    const appliedItems: CollectionItem[][] = [];
    const runtime: ProjectCollectionRefreshRuntime = {
      getCurrentProjectId: () => activeProjectId,
      logError: () => undefined,
      now: () => 200,
      reportError: () => undefined,
    };
    invalidateProjectCollectionFreshness('chapters', 'project-1');

    const staleRefresh = loadChapters(refreshPromises, request, false, {
      runtime,
      updateStore: (items) => appliedItems.push(items),
    });
    activeProjectId = 'project-2';
    invalidateProjectCollectionFreshness('chapters', 'project-1');
    activeProjectId = 'project-1';
    const currentRefresh = loadChapters(refreshPromises, request, false, {
      runtime,
      updateStore: (items) => appliedItems.push(items),
    });

    expect(requestCount).toBe(2);
    requestResolvers[0]?.([{ id: 'stale' }]);
    await expect(staleRefresh).resolves.toEqual([{ id: 'stale' }]);
    expect(appliedItems).toEqual([]);
    expect(isProjectCollectionFresh('chapters', 'project-1', 5000, 200)).toBe(false);

    requestResolvers[1]?.([{ id: 'current' }]);
    await expect(currentRefresh).resolves.toEqual([{ id: 'current' }]);
    expect(appliedItems).toEqual([[{ id: 'current' }]]);
    expect(isProjectCollectionFresh('chapters', 'project-1', 5000, 200)).toBe(true);
    expect(refreshPromises.size).toBe(0);
  });

  test('does not let an invalidated forced waiter replace a newer generation flight', async () => {
    const projectId = 'project-forced-generation';
    const refreshPromises: ProjectCollectionRefreshMap<CollectionItem> = new Map();
    let resolveExisting: ((items: CollectionItem[]) => void) | undefined;
    const existing = new Promise<CollectionItem[]>((resolve) => {
      resolveExisting = resolve;
    });
    refreshPromises.set(projectId, { generation: 0, promise: existing });
    let requestCount = 0;
    const forcedRefresh = loadChapters(refreshPromises, async () => {
      requestCount += 1;
      return [{ id: 'obsolete-forced' }];
    }, true, { projectId });

    invalidateProjectCollectionFreshness('chapters', projectId);
    const currentRefresh = loadChapters(refreshPromises, async () => {
      requestCount += 1;
      return [{ id: 'current' }];
    }, false, { projectId });
    resolveExisting?.([{ id: 'existing' }]);

    await expect(currentRefresh).resolves.toEqual([{ id: 'current' }]);
    await expect(forcedRefresh).resolves.toEqual([]);
    expect(requestCount).toBe(1);
    expect(refreshPromises.size).toBe(0);
  });
});
