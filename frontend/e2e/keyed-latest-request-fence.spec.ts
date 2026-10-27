import { expect, test } from '@playwright/test';

import { createKeyedLatestRequestFence } from '../src/utils/keyedLatestRequestFence';

test.describe('keyed latest request fence', () => {
  test('supersedes only an older request for the same key', () => {
    const fence = createKeyedLatestRequestFence<string>();
    const isOwnerActive = () => true;
    const firstA = fence.begin('template-a', isOwnerActive);
    const firstB = fence.begin('template-b', isOwnerActive);
    const secondA = fence.begin('template-a', isOwnerActive);

    expect(firstA.isCurrent()).toBe(false);
    expect(firstB.isCurrent()).toBe(true);
    expect(secondA.isCurrent()).toBe(true);
  });

  test('invalidates one key without affecting another key', () => {
    const fence = createKeyedLatestRequestFence<string>();
    const isOwnerActive = () => true;
    const ticketA = fence.begin('template-a', isOwnerActive);
    const ticketB = fence.begin('template-b', isOwnerActive);

    fence.invalidate('template-a');

    expect(ticketA.isCurrent()).toBe(false);
    expect(ticketB.isCurrent()).toBe(true);
  });

  test('invalidates every existing ticket and allows a new owner generation', () => {
    const fence = createKeyedLatestRequestFence<string>();
    const isOwnerActive = () => true;
    const staleA = fence.begin('template-a', isOwnerActive);
    const staleB = fence.begin('template-b', isOwnerActive);

    fence.invalidateAll();
    const currentA = fence.begin('template-a', isOwnerActive);

    expect(staleA.isCurrent()).toBe(false);
    expect(staleB.isCurrent()).toBe(false);
    expect(currentA.isCurrent()).toBe(true);
  });

  test('keeps an inactive owner ticket permanently inactive', () => {
    const fence = createKeyedLatestRequestFence<string>();
    let active = false;
    const inactive = fence.begin('template-a', () => active);
    active = true;

    expect(inactive.isCurrent()).toBe(false);
    expect(fence.begin('template-a', () => active).isCurrent()).toBe(true);
  });
});
