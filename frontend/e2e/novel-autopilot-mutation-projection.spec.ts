import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import { createNovelAutopilotMutationProjection } from '../src/features/novel-autopilot/mutationProjection';
import type { NovelAutopilotWorkbenchAction } from '../src/features/novel-autopilot/reducer';

test.describe('novel autopilot mutation projection', () => {
  test('keeps read invalidation and lifecycle projection outside the workbench hook', async () => {
    const [projectionSource, commandsSource, hookSource] = await Promise.all([
      readFile(new URL(
        '../src/features/novel-autopilot/mutationProjection.ts',
        import.meta.url,
      ), 'utf8'),
      readFile(new URL(
        '../src/features/novel-autopilot/commands.ts',
        import.meta.url,
      ), 'utf8'),
      readFile(new URL(
        '../src/features/novel-autopilot/useNovelAutopilotWorkbench.ts',
        import.meta.url,
      ), 'utf8'),
    ]);

    expect(projectionSource).not.toMatch(/from ['"]react['"]/);
    expect(projectionSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(commandsSource).toContain("from './mutationProjection'");
    expect(commandsSource.match(/createNovelAutopilotMutationProjection/g)).toHaveLength(3);
    expect(commandsSource).not.toMatch(
      /requestFence\.invalidate\(\);\s*dispatch\(\{ type: 'mutation_/,
    );
    expect(hookSource).not.toContain("from './mutationProjection'");
  });

  test('invalidates reads before projecting started, succeeded, and failed states', () => {
    const events: string[] = [];
    const actions: NovelAutopilotWorkbenchAction[] = [];
    const projection = createNovelAutopilotMutationProjection<{ runId: string }>({
      invalidateReads: () => events.push('invalidate'),
      dispatch: (action) => {
        actions.push(action);
        events.push(`dispatch:${action.type}`);
      },
      onSucceeded: ({ runId }) => events.push(`success:${runId}`),
    });

    projection.onStarted();
    projection.onSucceeded({ runId: 'run-1' });
    projection.onFailed('temporary failure');

    expect(events).toEqual([
      'invalidate',
      'dispatch:mutation_started',
      'invalidate',
      'success:run-1',
      'invalidate',
      'dispatch:mutation_failed',
    ]);
    expect(actions).toEqual([
      { type: 'mutation_started' },
      { type: 'mutation_failed', error: 'temporary failure' },
    ]);
  });

  test('keeps the caller-owned success projection distinct from shared failure actions', () => {
    const events: string[] = [];
    const projection = createNovelAutopilotMutationProjection<{ runId: string }>({
      invalidateReads: () => undefined,
      dispatch: (action) => events.push(`shared:${action.type}`),
      onSucceeded: ({ runId }) => events.push(`custom-success:${runId}`),
    });

    projection.onSucceeded({ runId: 'run-custom' });

    expect(events).toEqual(['custom-success:run-custom']);
  });
});
