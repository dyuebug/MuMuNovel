import { expect, test } from '@playwright/test';

import {
  createProjectCareerCache,
  type ProjectCareerCollection,
} from '../src/services/projectCareerCache';

const careers = (id: string): ProjectCareerCollection => ({
  mainCareers: [{
    id,
    project_id: 'project-1',
    name: id,
    type: 'main',
    stages: [],
    max_stage: 0,
    source: 'test',
  }],
  subCareers: [],
});

test.describe('project career cache', () => {
  test('shares one active load and then serves the cached collection', async () => {
    let resolveLoad: ((value: ProjectCareerCollection) => void) | undefined;
    let loadCount = 0;
    const cache = createProjectCareerCache(() => {
      loadCount += 1;
      return new Promise<ProjectCareerCollection>((resolve) => {
        resolveLoad = resolve;
      });
    });

    const first = cache.load('project-1');
    const shared = cache.load('project-1');
    expect(loadCount).toBe(1);
    resolveLoad?.(careers('career-1'));

    await expect(Promise.all([first, shared])).resolves.toEqual([
      careers('career-1'),
      careers('career-1'),
    ]);
    await expect(cache.load('project-1')).resolves.toEqual(careers('career-1'));
    expect(loadCount).toBe(1);
  });

  test('starts a new version after invalidation and never caches the stale response', async () => {
    const resolvers: Array<(value: ProjectCareerCollection) => void> = [];
    const cache = createProjectCareerCache(() => (
      new Promise<ProjectCareerCollection>((resolve) => resolvers.push(resolve))
    ));

    const stale = cache.load('project-1');
    cache.invalidate('project-1');
    const current = cache.load('project-1');
    expect(resolvers).toHaveLength(2);

    resolvers[1]?.(careers('current'));
    await expect(current).resolves.toEqual(careers('current'));
    resolvers[0]?.(careers('stale'));
    await expect(stale).resolves.toEqual(careers('stale'));

    expect(cache.get('project-1')).toEqual(careers('current'));
    await expect(cache.load('project-1')).resolves.toEqual(careers('current'));
  });

  test('keeps the new flight reusable after the stale flight settles', async () => {
    const resolvers: Array<(value: ProjectCareerCollection) => void> = [];
    let loadCount = 0;
    const cache = createProjectCareerCache(() => {
      loadCount += 1;
      return new Promise<ProjectCareerCollection>((resolve) => resolvers.push(resolve));
    });

    const stale = cache.load('project-1');
    cache.invalidate('project-1');
    const current = cache.load('project-1');
    resolvers[0]?.(careers('stale'));
    await stale;
    const sharedCurrent = cache.load('project-1');

    expect(loadCount).toBe(2);
    resolvers[1]?.(careers('current'));
    await expect(Promise.all([current, sharedCurrent])).resolves.toEqual([
      careers('current'),
      careers('current'),
    ]);
  });

  test('releases a failed flight so the same version can retry', async () => {
    const failure = new Error('career load failed');
    let loadCount = 0;
    const cache = createProjectCareerCache(async () => {
      loadCount += 1;
      if (loadCount === 1) {
        throw failure;
      }
      return careers('recovered');
    });

    await expect(cache.load('project-1')).rejects.toBe(failure);
    await expect(cache.load('project-1')).resolves.toEqual(careers('recovered'));
    expect(loadCount).toBe(2);
  });
});
