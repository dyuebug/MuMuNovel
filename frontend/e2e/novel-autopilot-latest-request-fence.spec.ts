import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import { createLatestRequestFence } from '../src/features/novel-autopilot/latestRequestFence';

test.describe('novel autopilot latest-request fence', () => {
  test('keeps latest-request ownership outside the session hook', async () => {
    const [fenceSource, sessionSource, hookSource] = await Promise.all([
      readFile(new URL('../src/features/novel-autopilot/latestRequestFence.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/useNovelAutopilotRunSession.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/useNovelAutopilotWorkbench.ts', import.meta.url), 'utf8'),
    ]);

    expect(fenceSource).not.toMatch(/from ['"]react['"]/);
    expect(fenceSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(sessionSource).toContain("from './latestRequestFence'");
    expect(sessionSource).not.toMatch(/requestEpochRef|const isCurrentRequest\b/);
    expect(hookSource).toContain("from './useNovelAutopilotRunSession'");
    expect(hookSource).not.toContain("from './latestRequestFence'");
  });

  test('allows only the latest active request ticket to remain current', () => {
    const fence = createLatestRequestFence();
    const first = fence.begin(() => true);
    const second = fence.begin(() => true);

    expect(first.isCurrent()).toBe(false);
    expect(second.isCurrent()).toBe(true);
  });

  test('invalidates a ticket when its project or run owner changes', () => {
    const fence = createLatestRequestFence();
    let activeProjectId = 'project-1';
    let activeRunId = 'run-1';
    const projectId = 'project-1';
    const runId = 'run-1';
    const ticket = fence.begin(() => (
      activeProjectId === projectId
      && activeRunId === runId
    ));

    expect(ticket.isCurrent()).toBe(true);
    activeRunId = 'run-2';
    expect(ticket.isCurrent()).toBe(false);
    activeRunId = runId;
    activeProjectId = 'project-2';
    expect(ticket.isCurrent()).toBe(false);
  });

  test('explicit invalidate rejects the current ticket', () => {
    const fence = createLatestRequestFence();
    const ticket = fence.begin(() => true);

    fence.invalidate();

    expect(ticket.isCurrent()).toBe(false);
  });

  test('an inactive owner cannot supersede another active request', () => {
    const fence = createLatestRequestFence();
    const activeTicket = fence.begin(() => true);
    const inactiveTicket = fence.begin(() => false);

    expect(inactiveTicket.isCurrent()).toBe(false);
    expect(activeTicket.isCurrent()).toBe(true);
  });

  test('owner deactivation after begin rejects the ticket without another request', () => {
    const fence = createLatestRequestFence();
    let active = true;
    const ticket = fence.begin(() => active);

    active = false;

    expect(ticket.isCurrent()).toBe(false);
  });
});
