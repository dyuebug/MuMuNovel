import { expect, test } from '@playwright/test';

import {
  markChapterOutlineAsExpanded,
  synchronizeOutlineChapterStatus,
} from '../src/store/outlineChapterStatus';
import { useStore } from '../src/store';
import type { Chapter, Outline, Project } from '../src/types';

const outline = (
  id: string,
  projectId: string,
  hasChapters?: boolean,
): Outline => ({
  id,
  project_id: projectId,
  title: id,
  content: '',
  order_index: 1,
  has_chapters: hasChapters,
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:00Z',
});

const chapter = (
  id: string,
  projectId: string,
  outlineId?: string,
): Chapter => ({
  id,
  project_id: projectId,
  title: id,
  chapter_number: 1,
  word_count: 0,
  status: 'draft',
  outline_id: outlineId,
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:00Z',
});

const project = (id: string): Project => ({
  id,
  title: id,
  current_words: 0,
  status: 'planning',
  outline_mode: 'one-to-many',
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:00Z',
});

test.describe('outline chapter derived state', () => {
  test('derives true and false from a complete current-project chapter snapshot', () => {
    const first = outline('outline-1', 'project-1', false);
    const second = outline('outline-2', 'project-1', true);

    const result = synchronizeOutlineChapterStatus(
      [first, second],
      'project-1',
      [chapter('chapter-1', 'project-1', 'outline-1')],
    );

    expect(result).toEqual([
      expect.objectContaining({ id: 'outline-1', has_chapters: true }),
      expect.objectContaining({ id: 'outline-2', has_chapters: false }),
    ]);
  });

  test('preserves other projects and ignores unrelated chapters', () => {
    const activeOutline = outline('outline-1', 'project-1', true);
    const otherProjectOutline = outline('outline-2', 'project-2', true);

    const result = synchronizeOutlineChapterStatus(
      [activeOutline, otherProjectOutline],
      'project-1',
      [chapter('chapter-2', 'project-2', 'outline-2')],
    );

    expect(result[0]).toEqual(expect.objectContaining({ has_chapters: false }));
    expect(result[1]).toBe(otherProjectOutline);
  });

  test('preserves the collection and item references when derived state is unchanged', () => {
    const expandedOutline = outline('outline-1', 'project-1', true);
    const outlines = [expandedOutline];

    const result = synchronizeOutlineChapterStatus(
      outlines,
      'project-1',
      [chapter('chapter-1', 'project-1', 'outline-1')],
    );

    expect(result).toBe(outlines);
    expect(result[0]).toBe(expandedOutline);
  });

  test('does not derive false without a project-owned complete snapshot', () => {
    const expandedOutline = outline('outline-1', 'project-1', true);
    const outlines = [expandedOutline];

    expect(synchronizeOutlineChapterStatus(outlines, undefined, [])).toBe(outlines);
  });

  test('marks a newly added outlined chapter as expanded without changing unrelated outlines', () => {
    const target = outline('outline-1', 'project-1', false);
    const unrelated = outline('outline-2', 'project-1', false);

    const result = markChapterOutlineAsExpanded(
      [target, unrelated],
      chapter('chapter-1', 'project-1', 'outline-1'),
    );

    expect(result[0]).toEqual(expect.objectContaining({ has_chapters: true }));
    expect(result[1]).toBe(unrelated);
  });

  test('keeps state unchanged for chapters without an outline association', () => {
    const outlines = [outline('outline-1', 'project-1', false)];

    expect(markChapterOutlineAsExpanded(
      outlines,
      chapter('chapter-1', 'project-1'),
    )).toBe(outlines);
  });

  test('wires a complete chapter snapshot into the shared Store outline state', () => {
    useStore.setState({
      currentProject: project('project-1'),
      currentChapter: null,
      chapters: [],
      outlines: [
        outline('outline-1', 'project-1', false),
        outline('outline-2', 'project-1', true),
      ],
    });

    useStore.getState().setChapters([
      chapter('chapter-1', 'project-1', 'outline-1'),
    ]);

    expect(useStore.getState().outlines).toEqual([
      expect.objectContaining({ id: 'outline-1', has_chapters: true }),
      expect.objectContaining({ id: 'outline-2', has_chapters: false }),
    ]);
  });

  test('marks a newly added chapter in the shared Store immediately', () => {
    useStore.setState({
      currentProject: project('project-1'),
      currentChapter: null,
      chapters: [],
      outlines: [outline('outline-1', 'project-1', false)],
    });

    useStore.getState().addChapter(
      chapter('chapter-1', 'project-1', 'outline-1'),
    );

    expect(useStore.getState().outlines[0]).toEqual(
      expect.objectContaining({ has_chapters: true }),
    );
  });
});
