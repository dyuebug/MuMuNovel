import { expect, test } from '@playwright/test';

import { pruneAnalysisTasksForChapterSnapshot } from '../src/features/chapters/analysisTaskSnapshot';
import { hasChapterContent } from '../src/features/chapters/chapterContent';
import { buildChapterGenerationAvailability } from '../src/features/chapters/generationAvailability';
import type { AnalysisTask, Chapter } from '../src/types';
import { useStore } from '../src/store';
import { parseChapterPlan } from '../src/features/chapters/expansionPlan';

test('normalizes legacy text and partial plans before preview or editing', () => {
  expect(parseChapterPlan('旧版文本').narrative_goal).toBe('旧版文本');
  expect(parseChapterPlan('{"plot_summary":"Opening","scenes":[{"location":"Bridge"}]}')).toMatchObject({
    narrative_goal: 'Opening', key_events: [], character_focus: [],
    scenes: [{ location: 'Bridge', characters: [], purpose: '' }],
  });
});

test('rejects unsafe plan shapes before rendering', () => {
  for (const value of ['[]', '{"key_events":{}}', '{"scenes":[null]}', '{"character_focus":[1]}']) {
    expect(() => parseChapterPlan(value)).toThrow();
  }
});

const summary = (number: number, hasContent: boolean): Chapter => ({
  id: `chapter-${number}`,
  project_id: 'project',
  title: `Chapter ${number}`,
  chapter_number: number,
  has_content: hasContent,
  word_count: 0,
  status: 'draft',
  created_at: '2026-08-12T00:00:00Z',
  updated_at: null,
});

test.describe('chapter content availability', () => {
  test('keeps full text out of the directory and preserves the open editor on refresh', () => {
    const chapter = { ...summary(1, false), outline_id: 'outline', outline_title: 'Outline A' };
    const detail = { ...chapter, content: 'a'.repeat(500) };
    const store = useStore.getState();
    store.setChapters([chapter]);
    store.setCurrentChapter(detail);
    const saved = { ...detail, data: detail, success: true, outline_title: undefined };
    store.updateChapter(chapter.id, saved);
    const [listed] = useStore.getState().chapters;
    expect(listed).toMatchObject({ has_content: true, content_preview: 'a'.repeat(151), outline_title: 'Outline A' });
    expect(listed).not.toHaveProperty('data');
    expect(listed).not.toHaveProperty('content');
    store.setChapters([detail]);
    expect(useStore.getState().currentChapter?.content).toBe(detail.content);
    expect(useStore.getState().chapters[0]).not.toHaveProperty('content');
    store.updateChapter(chapter.id, { content: null });
    expect(useStore.getState().chapters[0]).toMatchObject({ has_content: false, content_preview: null });
    store.setChapters([]);
    expect(useStore.getState().currentChapter).toBeNull();
  });

  test('uses the list flag only when the response omits the body', () => {
    expect(hasChapterContent({})).toBe(false);
    expect(hasChapterContent({ has_content: true })).toBe(true);
    expect(hasChapterContent({ has_content: false })).toBe(false);
    expect(hasChapterContent({ content: '正文' })).toBe(true);
    expect(hasChapterContent({ content: '正文', has_content: false })).toBe(true);
    for (const content of [null, '', ' \n\t　']) {
      expect(hasChapterContent({ content, has_content: true })).toBe(false);
    }
  });

  test('starts generation at the first empty summary and keeps prior analysis', () => {
    const written = summary(1, true);
    const empty = summary(2, false);
    const chapters = [written, empty, summary(3, false)];
    const availability = buildChapterGenerationAvailability(chapters);

    expect(availability.firstIncompleteChapter).toBe(empty);
    expect(availability.batchStartChapterOptions).toEqual([empty]);
    expect(availability.chapterGenerationStateById['chapter-3']?.disabledReason).toBe('请先完成前序章节：2');

    const task: AnalysisTask = {
      has_task: true,
      task_id: 'task-1',
      chapter_id: written.id,
      status: 'completed',
      progress: 100,
    };
    const tasks = { [written.id]: task };
    expect(pruneAnalysisTasksForChapterSnapshot(tasks, chapters)).toBe(tasks);
    expect(pruneAnalysisTasksForChapterSnapshot(tasks, [{ ...written, content: null }])).toEqual({});
  });
});
