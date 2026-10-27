import { expect, test } from '@playwright/test';

import {
  createProjectWritingStyleCache,
  runProjectWritingStyleMutation,
  type ProjectWritingStyleCacheEntry,
} from '../src/services/projectWritingStyleCache';
import type { WritingStyle } from '../src/types';

const style = (id: number, name: string): WritingStyle => ({
  id,
  user_id: null,
  name,
  style_type: 'preset',
  prompt_content: `${name} prompt`,
  is_default: false,
  order_index: id,
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:00Z',
});

const entry = (id: number, name: string): ProjectWritingStyleCacheEntry => ({
  styles: [style(id, name)],
});

function createDeferred<T>() {
  let resolvePromise: ((value: T) => void) | undefined;
  let rejectPromise: ((reason: unknown) => void) | undefined;
  const promise = new Promise<T>((resolve, reject) => {
    resolvePromise = resolve;
    rejectPromise = reject;
  });
  return {
    promise,
    resolve: (value: T) => resolvePromise?.(value),
    reject: (reason: unknown) => rejectPromise?.(reason),
  };
}

test.describe('project writing style cache', () => {
  test('shares one active load and serves the cached entry', async () => {
    const cache = createProjectWritingStyleCache();
    const deferred = createDeferred<ProjectWritingStyleCacheEntry | undefined>();
    let loadCount = 0;
    const loader = () => {
      loadCount += 1;
      return deferred.promise;
    };

    const first = cache.load('project-1', loader);
    const shared = cache.load('project-1', loader);
    expect(loadCount).toBe(1);
    deferred.resolve(entry(1, 'Shared'));

    await expect(Promise.all([first, shared])).resolves.toEqual([
      entry(1, 'Shared'),
      entry(1, 'Shared'),
    ]);
    await expect(cache.load('project-1', loader)).resolves.toEqual(entry(1, 'Shared'));
    expect(loadCount).toBe(1);
  });

  test('drops an invalidated late response and starts a new project generation', async () => {
    const cache = createProjectWritingStyleCache();
    const deferredLoads = [
      createDeferred<ProjectWritingStyleCacheEntry | undefined>(),
      createDeferred<ProjectWritingStyleCacheEntry | undefined>(),
    ];
    let loadCount = 0;
    const loader = () => deferredLoads[loadCount++]?.promise ?? Promise.resolve(undefined);

    const stale = cache.load('project-1', loader);
    cache.invalidate('project-1');
    const current = cache.load('project-1', loader);
    expect(loadCount).toBe(2);

    deferredLoads[0]?.resolve(entry(1, 'Stale'));
    await expect(stale).resolves.toBeUndefined();
    expect(cache.get('project-1')).toBeUndefined();

    deferredLoads[1]?.resolve(entry(2, 'Current'));
    await expect(current).resolves.toEqual(entry(2, 'Current'));
    expect(cache.get('project-1')).toEqual(entry(2, 'Current'));
  });

  test('global invalidation clears every project and rejects all older generations', async () => {
    const cache = createProjectWritingStyleCache();
    const deferred = createDeferred<ProjectWritingStyleCacheEntry | undefined>();
    await cache.load('project-a', async () => entry(1, 'Project A'));
    const loadingB = cache.load('project-b', () => deferred.promise);

    cache.invalidate();
    expect(cache.get('project-a')).toBeUndefined();
    deferred.resolve(entry(2, 'Project B stale'));
    await expect(loadingB).resolves.toBeUndefined();
    expect(cache.get('project-b')).toBeUndefined();
  });

  test('old flight cleanup cannot remove a newer generation flight', async () => {
    const cache = createProjectWritingStyleCache();
    const staleDeferred = createDeferred<ProjectWritingStyleCacheEntry | undefined>();
    const currentDeferred = createDeferred<ProjectWritingStyleCacheEntry | undefined>();
    let loadCount = 0;
    const loader = () => {
      loadCount += 1;
      return loadCount === 1 ? staleDeferred.promise : currentDeferred.promise;
    };

    const stale = cache.load('project-1', loader);
    cache.invalidate('project-1');
    const current = cache.load('project-1', loader);
    staleDeferred.resolve(entry(1, 'Stale'));
    await stale;
    const sharedCurrent = cache.load('project-1', loader);

    expect(loadCount).toBe(2);
    currentDeferred.resolve(entry(2, 'Current'));
    await expect(Promise.all([current, sharedCurrent])).resolves.toEqual([
      entry(2, 'Current'),
      entry(2, 'Current'),
    ]);
  });

  test('releases a failed flight so the same generation can retry', async () => {
    const cache = createProjectWritingStyleCache();
    const failure = new Error('style load failed');
    let loadCount = 0;
    const loader = async () => {
      loadCount += 1;
      if (loadCount === 1) {
        throw failure;
      }
      return entry(2, 'Recovered');
    };

    await expect(cache.load('project-1', loader)).rejects.toBe(failure);
    await expect(cache.load('project-1', loader)).resolves.toEqual(entry(2, 'Recovered'));
    expect(loadCount).toBe(2);
  });

  test('invalidates only after a successful mutation and preserves its scope', async () => {
    const invalidations: Array<string | undefined> = [];
    const invalidate = (projectId?: string) => invalidations.push(projectId);

    await expect(runProjectWritingStyleMutation(
      async () => 'updated',
      'project-1',
      invalidate,
    )).resolves.toBe('updated');
    await expect(runProjectWritingStyleMutation(
      async () => {
        throw new Error('mutation failed');
      },
      undefined,
      invalidate,
    )).rejects.toThrow('mutation failed');

    expect(invalidations).toEqual(['project-1']);
  });

  test('prevents a read started before a successful mutation from restoring stale data', async () => {
    const cache = createProjectWritingStyleCache();
    const staleRead = createDeferred<ProjectWritingStyleCacheEntry | undefined>();
    const mutation = createDeferred<string>();
    const loading = cache.load('project-1', () => staleRead.promise);
    const mutating = runProjectWritingStyleMutation(
      () => mutation.promise,
      'project-1',
      cache.invalidate,
    );

    mutation.resolve('updated');
    await expect(mutating).resolves.toBe('updated');
    staleRead.resolve(entry(1, 'Stale'));

    await expect(loading).resolves.toBeUndefined();
    expect(cache.get('project-1')).toBeUndefined();
    await expect(cache.load(
      'project-1',
      async () => entry(2, 'Current'),
    )).resolves.toEqual(entry(2, 'Current'));
  });
});
