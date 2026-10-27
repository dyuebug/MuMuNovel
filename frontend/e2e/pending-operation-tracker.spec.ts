import { expect, test } from '@playwright/test';

import {
  createKeyedPendingOperationTracker,
  createPendingOperationTracker,
} from '../src/utils/pendingOperationTracker';

test.describe('pending operation tracker', () => {
  test('stays pending until every current operation finishes', () => {
    const states: boolean[] = [];
    const tracker = createPendingOperationTracker((pending) => states.push(pending));
    const finishFirst = tracker.begin();
    const finishSecond = tracker.begin();

    finishFirst();
    expect(states).toEqual([true]);
    finishSecond();

    expect(states).toEqual([true, false]);
  });

  test('does not let an invalidated operation finish a new owner', () => {
    const states: boolean[] = [];
    const tracker = createPendingOperationTracker((pending) => states.push(pending));
    const finishStale = tracker.begin();

    tracker.invalidateAll();
    const finishCurrent = tracker.begin();
    finishStale();

    expect(states).toEqual([true, true]);
    finishCurrent();
    expect(states).toEqual([true, true, false]);
  });

  test('makes finish idempotent', () => {
    const states: boolean[] = [];
    const tracker = createPendingOperationTracker((pending) => states.push(pending));
    const finish = tracker.begin();

    finish();
    finish();

    expect(states).toEqual([true, false]);
  });
});

test.describe('keyed pending operation tracker', () => {
  test('publishes independent keys while preserving repeated-key counts', () => {
    const states: string[][] = [];
    const tracker = createKeyedPendingOperationTracker<string>((keys) => {
      states.push([...keys].sort());
    });

    const finishA1 = tracker.begin('a');
    const finishA2 = tracker.begin('a');
    const finishB = tracker.begin('b');
    finishA1();
    finishB();
    finishA2();

    expect(states).toEqual([
      ['a'],
      ['a', 'b'],
      ['a'],
      [],
    ]);
  });

  test('invalidates existing finishes without affecting a new generation', () => {
    const states: string[][] = [];
    const tracker = createKeyedPendingOperationTracker<string>((keys) => {
      states.push([...keys].sort());
    });

    const finishOld = tracker.begin('old');
    tracker.invalidateAll();
    const finishNew = tracker.begin('new');
    finishOld();
    finishNew();

    expect(states).toEqual([
      ['old'],
      [],
      ['new'],
      [],
    ]);
  });
});
