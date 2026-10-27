import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  buildNovelAutopilotCreateRunRequest,
  NOVEL_AUTOPILOT_CREATE_RUN_DEFAULTS,
  type NovelAutopilotCreateRunFormValues,
} from '../src/features/novel-autopilot/createRunModel';

const buildValues = (
  overrides: Partial<NovelAutopilotCreateRunFormValues> = {},
): NovelAutopilotCreateRunFormValues => ({
  ...NOVEL_AUTOPILOT_CREATE_RUN_DEFAULTS,
  ...overrides,
});

test.describe('novel autopilot create-run model', () => {
  test('keeps request modeling and form rendering behind explicit ownership boundaries', async () => {
    const [modelSource, componentSource, workbenchSource] = await Promise.all([
      readFile(new URL('../src/features/novel-autopilot/createRunModel.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/NovelAutopilotCreateRunPanel.tsx', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/NovelAutopilotWorkbench.tsx', import.meta.url), 'utf8'),
    ]);

    expect(modelSource).not.toMatch(/from ['"](?:react|antd|@ant-design\/icons)['"]/);
    expect(modelSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(componentSource).toContain("from './createRunModel'");
    expect(componentSource).not.toContain("from './NovelAutopilotWorkbench'");
    expect(workbenchSource).toContain("from './NovelAutopilotCreateRunPanel'");
    expect(workbenchSource).not.toMatch(
      /const (?:CreateRunPanel|DEFAULT_FORM_VALUES|buildCreateRequest)\b|Form\.useForm/,
    );
  });

  test('builds the complete default request without enabling destructive regeneration', () => {
    expect(buildNovelAutopilotCreateRunRequest(buildValues())).toEqual({
      total_chapters: 100,
      config: {
        execution_scope: 'complete_book',
        human_gate_mode: 'high_risk_only',
        gate_interval: 5,
        next_chapter_count: null,
        max_chapters: 200,
        max_tokens: 4_000_000,
        max_estimated_cost: null,
        max_runtime_seconds: 604_800,
        max_step_attempts: 3,
        max_consecutive_provider_failures: 5,
        max_consecutive_quality_failures: 5,
        regenerate_existing: false,
        run_book_review: true,
        run_book_polish: true,
        export_format: 'txt',
      },
    });
  });

  test('keeps next-chapter count only for the matching execution scope', () => {
    const nextChapters = buildNovelAutopilotCreateRunRequest(buildValues({
      execution_scope: 'next_n_chapters',
      next_chapter_count: 7,
    }));
    const completeBook = buildNovelAutopilotCreateRunRequest(buildValues({
      execution_scope: 'complete_book',
      next_chapter_count: 7,
    }));

    expect(nextChapters.config.next_chapter_count).toBe(7);
    expect(completeBook.config.next_chapter_count).toBeNull();
  });

  test('normalizes an empty cost budget and does not mutate form values', () => {
    const values = buildValues({
      max_estimated_cost: 0,
      run_book_review: false,
      run_book_polish: false,
    });
    const snapshot = structuredClone(values);

    const request = buildNovelAutopilotCreateRunRequest(values);

    expect(request.config.max_estimated_cost).toBeNull();
    expect(request.config.run_book_review).toBe(false);
    expect(request.config.run_book_polish).toBe(false);
    expect(values).toEqual(snapshot);
  });
});
