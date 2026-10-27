import { expect, test } from '@playwright/test';

import { createKeyedMutationCoordinator } from '../src/utils/keyedMutationCoordinator';

const createDeferred = () => {
  let resolvePromise: (() => void) | undefined;
  const promise = new Promise<void>((resolve) => {
    resolvePromise = resolve;
  });
  return {
    promise,
    resolve: () => resolvePromise?.(),
  };
};

test.describe('keyed mutation coordinator', () => {
  test('serializes mutations for the same key in trigger order', async () => {
    const coordinator = createKeyedMutationCoordinator<string>();
    const firstRelease = createDeferred();
    const events: string[] = [];

    const first = coordinator.run('template-a', async () => {
      events.push('first-start');
      await firstRelease.promise;
      events.push('first-end');
    });
    const second = coordinator.run('template-a', async () => {
      events.push('second-start');
    });

    await expect.poll(() => events).toEqual(['first-start']);
    firstRelease.resolve();
    await Promise.all([first, second]);

    expect(events).toEqual(['first-start', 'first-end', 'second-start']);
  });

  test('allows different keys to mutate concurrently', async () => {
    const coordinator = createKeyedMutationCoordinator<string>();
    const release = createDeferred();
    const events: string[] = [];

    const first = coordinator.run('template-a', async () => {
      events.push('a-start');
      await release.promise;
    });
    const second = coordinator.run('template-b', async () => {
      events.push('b-start');
      await release.promise;
    });

    await expect.poll(() => events.sort()).toEqual(['a-start', 'b-start']);
    release.resolve();
    await Promise.all([first, second]);
  });

  test('runs an exclusive mutation between existing and subsequent keyed work', async () => {
    const coordinator = createKeyedMutationCoordinator<string>();
    const keyedRelease = createDeferred();
    const exclusiveRelease = createDeferred();
    const events: string[] = [];

    const existing = coordinator.run('template-a', async () => {
      events.push('existing-start');
      await keyedRelease.promise;
      events.push('existing-end');
    });
    const exclusive = coordinator.runExclusive(async () => {
      events.push('exclusive-start');
      await exclusiveRelease.promise;
      events.push('exclusive-end');
    });
    const subsequent = coordinator.run('template-b', async () => {
      events.push('subsequent-start');
    });

    await expect.poll(() => events).toEqual(['existing-start']);
    keyedRelease.resolve();
    await expect.poll(() => events).toEqual([
      'existing-start',
      'existing-end',
      'exclusive-start',
    ]);
    exclusiveRelease.resolve();
    await Promise.all([existing, exclusive, subsequent]);

    expect(events).toEqual([
      'existing-start',
      'existing-end',
      'exclusive-start',
      'exclusive-end',
      'subsequent-start',
    ]);
  });

  test('continues queued work after a failed predecessor', async () => {
    const coordinator = createKeyedMutationCoordinator<string>();
    const failure = coordinator.run('template-a', async () => {
      throw new Error('mutation failed');
    });
    const recovered = coordinator.run('template-a', async () => 'recovered');

    await expect(failure).rejects.toThrow('mutation failed');
    await expect(recovered).resolves.toBe('recovered');
  });
});
