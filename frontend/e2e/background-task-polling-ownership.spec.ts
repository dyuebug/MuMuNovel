import { expect, test } from '@playwright/test';

import { createBackgroundTaskPollingCommands } from '../src/features/background-tasks/commands';
import {
  claimBackgroundTaskPollingOwner,
  releaseBackgroundTaskPollingOwner,
} from '../src/store/backgroundTaskPollingOwnership';

test.describe('background task polling ownership commands', () => {
  test('forwards ownership commands without exposing the Store to consumers', () => {
    const calls: string[] = [];
    const { claimBackgroundTaskPolling, releaseBackgroundTaskPolling } = (
      createBackgroundTaskPollingCommands({
        claimTaskPolling: (taskId, ownerId) => calls.push(`claim:${taskId}:${ownerId}`),
        releaseTaskPolling: (taskId, ownerId) => calls.push(`release:${taskId}:${ownerId}`),
      })
    );

    claimBackgroundTaskPolling('task-1', 'chapter-session-1');
    releaseBackgroundTaskPolling('task-1', 'chapter-session-1');

    expect(calls).toEqual([
      'claim:task-1:chapter-session-1',
      'release:task-1:chapter-session-1',
    ]);
  });

  test('preserves the owner fence in the shared Store model', () => {
    const initialOwners = {};
    const claimed = claimBackgroundTaskPollingOwner(initialOwners, 'task-1', 'chapter-session-1');
    const duplicateClaim = claimBackgroundTaskPollingOwner(
      claimed,
      'task-1',
      'chapter-session-1',
    );
    const wrongRelease = releaseBackgroundTaskPollingOwner(
      claimed,
      'task-1',
      'different-session',
    );
    const released = releaseBackgroundTaskPollingOwner(
      claimed,
      'task-1',
      'chapter-session-1',
    );

    expect(initialOwners).toEqual({});
    expect(claimed).toEqual({ 'task-1': 'chapter-session-1' });
    expect(duplicateClaim).toBe(claimed);
    expect(wrongRelease).toBe(claimed);
    expect(released).toEqual({});
  });
});
