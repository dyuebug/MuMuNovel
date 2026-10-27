import { expect, test } from '@playwright/test';

import { buildAutopilotProjectDataRevision } from '../src/features/novel-autopilot/projectDataRevision';
import type {
  AutopilotProjectDataRevision,
  AutopilotProjectDataSource,
} from '../src/features/novel-autopilot/projectDataRevision';
import {
  createAutopilotProjectDataRefreshFlightCoordinator,
  refreshAutopilotProjectDataSources,
  type AutopilotProjectDataRefreshOperations,
} from '../src/features/novel-autopilot/projectDataRefreshCoordinator';
import type {
  NovelAutopilotHumanDecisionEvent,
  NovelAutopilotStepRun,
  NovelAutopilotStepType,
} from '../src/features/novel-autopilot/types';

const sourceNames: readonly AutopilotProjectDataSource[] = [
  'project',
  'careers',
  'characters',
  'outlines',
  'chapters',
];

const createRevision = (
  key: string,
  sources: readonly AutopilotProjectDataSource[] = sourceNames,
): AutopilotProjectDataRevision => ({
  key,
  sources,
  sourceFingerprints: Object.fromEntries(
    sources.map((source) => [source, `${source}:${key}`]),
  ),
});

const createStep = (
  id: string,
  stepType: NovelAutopilotStepType,
  overrides: Partial<NovelAutopilotStepRun> = {},
): NovelAutopilotStepRun => ({
  id,
  run_id: 'run-1',
  step_key: `step:${id}`,
  step_type: stepType,
  phase: 'chapter_loop',
  chapter_id: null,
  chapter_number: null,
  attempt: 1,
  run_epoch: 1,
  status: 'completed',
  background_task_id: null,
  quality_decision: 'accept',
  error_code: null,
  candidate_id: null,
  started_at: '2026-08-14T00:00:00Z',
  completed_at: '2026-08-14T00:00:01Z',
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:01Z',
  ...overrides,
});

const createDecision = (
  id: string,
  overrides: Partial<NovelAutopilotHumanDecisionEvent> = {},
): NovelAutopilotHumanDecisionEvent => ({
  id,
  decision: 'accept',
  source_step_id: 'step-1',
  run_version_before: 1,
  run_version_after: 2,
  run_epoch_before: 1,
  run_epoch_after: 1,
  has_guidance: false,
  created_at: '2026-08-14T00:00:02Z',
  ...overrides,
});

test.describe('autopilot project data refresh coordination', () => {
  test('builds revisions only from terminal project-data writing steps', () => {
    const writingStepTypes: NovelAutopilotStepType[] = [
      'foundation',
      'world_building',
      'career_design',
      'character_design',
      'organization_design',
      'outline',
      'outline_expand',
      'chapter_generate',
      'chapter_analyze',
      'chapter_repair',
      'book_polish',
    ];
    const nonWritingStepTypes: NovelAutopilotStepType[] = [
      'validate',
      'book_review',
      'export',
    ];
    const terminalWrites = writingStepTypes.map((stepType, index) => (
      createStep(`write-${index}`, stepType)
    ));
    const ignoredSteps = [
      ...nonWritingStepTypes.map((stepType, index) => (
        createStep(`read-${index}`, stepType)
      )),
      createStep('queued-write', 'chapter_generate', { status: 'queued' }),
      createStep('running-write', 'chapter_repair', { status: 'running' }),
    ];

    const revision = buildAutopilotProjectDataRevision(
      [...ignoredSteps, ...terminalWrites],
      [],
    );

    expect(revision).not.toBeNull();
    expect(revision?.sources).toEqual(sourceNames);
    const projectPayload = JSON.parse(revision?.sourceFingerprints.project ?? '') as {
      writes: Array<{ id: string }>;
      decisions: unknown[];
    };
    expect(projectPayload.writes.map((write) => write.id)).toEqual(
      terminalWrites
        .filter((step) => ['foundation', 'world_building', 'outline', 'outline_expand',
          'chapter_generate', 'chapter_repair', 'book_polish'].includes(step.step_type))
        .map((step) => step.id)
        .sort(),
    );
    expect(projectPayload.decisions).toEqual([]);
  });

  test('keeps step revisions stable across response ordering and detects material updates', () => {
    const first = createStep('step-b', 'chapter_generate');
    const second = createStep('step-a', 'chapter_analyze');

    const ordered = buildAutopilotProjectDataRevision([first, second], []);
    const reversed = buildAutopilotProjectDataRevision([second, first], []);
    const updated = buildAutopilotProjectDataRevision([
      first,
      createStep('step-a', 'chapter_analyze', {
        error_code: 'chapter_analysis_auto_repair',
        quality_decision: 'auto_repair',
        updated_at: '2026-08-14T00:00:03Z',
      }),
    ], []);

    expect(reversed).toEqual(ordered);
    expect(updated?.key).not.toBe(ordered?.key);
  });

  test('uses human decisions as refresh revisions even without completed writing steps', () => {
    const laterDecision = createDecision('decision-b', { run_version_after: 3 });
    const earlierDecision = createDecision('decision-a');

    const revision = buildAutopilotProjectDataRevision(
      [createStep('running-write', 'chapter_generate', { status: 'running' })],
      [laterDecision, earlierDecision],
    );

    expect(revision).not.toBeNull();
    expect(revision?.sources).toEqual(['project', 'chapters']);
    const payload = JSON.parse(revision?.sourceFingerprints.project ?? '') as {
      writes: unknown[];
      decisions: Array<{ id: string; runVersionAfter: number }>;
    };
    expect(payload.writes).toEqual([]);
    expect(payload.decisions).toEqual([
      expect.objectContaining({ id: 'decision-a', runVersionAfter: 2 }),
      expect.objectContaining({ id: 'decision-b', runVersionAfter: 3 }),
    ]);
  });

  test('derives narrow refresh sources from the completed step types', () => {
    const chapterRevision = buildAutopilotProjectDataRevision([
      createStep('chapter', 'chapter_generate'),
    ], []);
    const characterRevision = buildAutopilotProjectDataRevision([
      createStep('characters', 'character_design'),
    ], []);
    const analysisRevision = buildAutopilotProjectDataRevision([
      createStep('analysis', 'chapter_analyze'),
    ], []);

    expect(chapterRevision?.sources).toEqual(['project', 'chapters']);
    expect(characterRevision?.sources).toEqual(['careers', 'characters']);
    expect(analysisRevision?.sources).toEqual(['careers', 'characters', 'chapters']);
  });

  test('keeps unchanged historical data-source fingerprints stable', () => {
    const career = createStep('career', 'career_design');
    const characters = createStep('characters', 'character_design');
    const outline = createStep('outline', 'outline');
    const chapter = createStep('chapter', 'chapter_generate');
    const initial = buildAutopilotProjectDataRevision(
      [career, characters, outline, chapter],
      [],
    );
    const chapterUpdated = buildAutopilotProjectDataRevision([
      career,
      characters,
      outline,
      { ...chapter, updated_at: '2026-08-14T00:00:04Z' },
    ], []);

    expect(chapterUpdated?.sourceFingerprints.careers)
      .toBe(initial?.sourceFingerprints.careers);
    expect(chapterUpdated?.sourceFingerprints.characters)
      .toBe(initial?.sourceFingerprints.characters);
    expect(chapterUpdated?.sourceFingerprints.outlines)
      .toBe(initial?.sourceFingerprints.outlines);
    expect(chapterUpdated?.sourceFingerprints.project)
      .not.toBe(initial?.sourceFingerprints.project);
    expect(chapterUpdated?.sourceFingerprints.chapters)
      .not.toBe(initial?.sourceFingerprints.chapters);
  });

  test('ignores human decisions that do not apply shared project data', () => {
    expect(buildAutopilotProjectDataRevision([], [
      createDecision('retry', { decision: 'retry' }),
      createDecision('repair', { decision: 'repair' }),
      createDecision('stop', { decision: 'stop' }),
    ])).toBeNull();
  });

  test('starts every shared data refresh before waiting for any result', async () => {
    const started: string[] = [];
    let releaseProject: (() => void) | undefined;
    const projectRelease = new Promise<void>((resolve) => {
      releaseProject = resolve;
    });
    const operation = (source: string, waitFor?: Promise<void>) => async () => {
      started.push(source);
      await waitFor;
    };

    const refresh = refreshAutopilotProjectDataSources({
      refreshProject: operation('project', projectRelease),
      refreshCareers: operation('careers'),
      refreshCharacters: operation('characters'),
      refreshOutlines: operation('outlines'),
      refreshChapters: operation('chapters'),
    }, sourceNames);

    await Promise.resolve();
    expect(started).toEqual(sourceNames);
    releaseProject?.();
    await refresh;
  });

  test('aggregates failures after all shared data refreshes have started', async () => {
    const started: string[] = [];
    const careerError = new Error('careers unavailable');
    const chapterError = new Error('chapters unavailable');
    const operation = (source: string, error?: Error) => () => {
      started.push(source);
      if (error) {
        throw error;
      }
      return Promise.resolve();
    };
    const operations: AutopilotProjectDataRefreshOperations = {
      refreshProject: operation('project'),
      refreshCareers: operation('careers', careerError),
      refreshCharacters: operation('characters'),
      refreshOutlines: operation('outlines'),
      refreshChapters: operation('chapters', chapterError),
    };

    const capturedError = await refreshAutopilotProjectDataSources(operations, sourceNames).then(
      () => null,
      (error: unknown) => error,
    );

    expect(started).toEqual(sourceNames);
    expect(capturedError).toBeInstanceOf(AggregateError);
    expect((capturedError as AggregateError).errors).toEqual([careerError, chapterError]);
  });

  test('starts only the requested shared data refreshes', async () => {
    const started: string[] = [];
    const operation = (source: string) => async () => {
      started.push(source);
    };

    await refreshAutopilotProjectDataSources({
      refreshProject: operation('project'),
      refreshCareers: operation('careers'),
      refreshCharacters: operation('characters'),
      refreshOutlines: operation('outlines'),
      refreshChapters: operation('chapters'),
    }, ['project', 'chapters']);

    expect(started).toEqual(['project', 'chapters']);
  });

  test('reuses the same revision only within one mounted owner', async () => {
    const releases: Array<() => void> = [];
    let refreshCount = 0;
    const coordinator = createAutopilotProjectDataRefreshFlightCoordinator(async () => {
      refreshCount += 1;
      await new Promise<void>((resolve) => releases.push(resolve));
    });
    const owner = coordinator.createOwner();

    const first = owner.refresh('project-1', createRevision('revision-1'));
    const duplicate = owner.refresh('project-1', createRevision('revision-1'));
    await expect.poll(() => refreshCount).toBe(1);
    releases.shift()?.();

    await expect(first).resolves.toBeUndefined();
    await expect(duplicate).resolves.toBeUndefined();
    expect(refreshCount).toBe(1);
  });

  test('runs a complete refresh when the same project and revision gets a new owner', async () => {
    const releases: Array<() => void> = [];
    let refreshCount = 0;
    const coordinator = createAutopilotProjectDataRefreshFlightCoordinator(async () => {
      refreshCount += 1;
      await new Promise<void>((resolve) => releases.push(resolve));
    });
    const oldOwner = coordinator.createOwner();
    const newOwner = coordinator.createOwner();

    const staleRefresh = oldOwner.refresh('project-1', createRevision('revision-1'));
    const remountedRefresh = newOwner.refresh('project-1', createRevision('revision-1'));
    await expect.poll(() => refreshCount).toBe(1);
    releases.shift()?.();
    await expect(staleRefresh).resolves.toBeUndefined();
    await expect.poll(() => refreshCount).toBe(2);
    releases.shift()?.();

    await expect(remountedRefresh).resolves.toBeUndefined();
  });

  test('starts a new owner refresh after an older owner fails', async () => {
    const refreshError = new Error('stale owner refresh failed');
    let refreshCount = 0;
    const coordinator = createAutopilotProjectDataRefreshFlightCoordinator(async () => {
      refreshCount += 1;
      if (refreshCount === 1) {
        throw refreshError;
      }
    });
    const oldOwner = coordinator.createOwner();
    const newOwner = coordinator.createOwner();

    const staleRefresh = oldOwner.refresh('project-1', createRevision('revision-1'));
    const remountedRefresh = newOwner.refresh('project-1', createRevision('revision-1'));

    await expect(staleRefresh).rejects.toBe(refreshError);
    await expect(remountedRefresh).resolves.toBeUndefined();
    expect(refreshCount).toBe(2);
  });

  test('does not start queued work after its owner is disposed', async () => {
    let releaseActive: (() => void) | undefined;
    const activeRelease = new Promise<void>((resolve) => {
      releaseActive = resolve;
    });
    const refreshedProjects: string[] = [];
    const coordinator = createAutopilotProjectDataRefreshFlightCoordinator(async (projectId) => {
      refreshedProjects.push(projectId);
      if (projectId === 'project-1') {
        await activeRelease;
      }
    });
    const activeOwner = coordinator.createOwner();
    const disposedOwner = coordinator.createOwner();

    const activeRefresh = activeOwner.refresh('project-1', createRevision('revision-1'));
    const queuedRefresh = disposedOwner.refresh('project-1', createRevision('revision-1'));
    disposedOwner.dispose();
    releaseActive?.();

    await expect(activeRefresh).resolves.toBeUndefined();
    await expect(queuedRefresh).resolves.toBeUndefined();
    expect(refreshedProjects).toEqual(['project-1']);
  });
});
