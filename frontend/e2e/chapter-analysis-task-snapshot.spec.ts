import { expect, test } from '@playwright/test';

import {
  mergeAnalysisTaskStatusSnapshot,
  pruneAnalysisTasksForChapterSnapshot,
  type ChapterAnalysisTaskMap,
} from '../src/features/chapters/analysisTaskSnapshot';
import type { AnalysisTask } from '../src/types';

const buildTask = (
  chapterId: string,
  status: AnalysisTask['status'] = 'completed',
  taskId = `task-${chapterId}`,
): AnalysisTask => ({
  has_task: status !== 'none',
  task_id: status === 'none' ? null : taskId,
  chapter_id: chapterId,
  status,
  progress: status === 'completed' ? 100 : 0,
});

test.describe('chapter analysis task snapshots', () => {
  test('prunes deleted chapters and chapters whose content is empty', () => {
    const tasks: ChapterAnalysisTaskMap = {
      'chapter-1': buildTask('chapter-1'),
      'chapter-2': buildTask('chapter-2'),
      'chapter-3': buildTask('chapter-3'),
    };

    const result = pruneAnalysisTasksForChapterSnapshot(tasks, [
      { id: 'chapter-1', content: 'kept content' },
      { id: 'chapter-2', content: '   ' },
    ]);

    expect(result).toEqual({ 'chapter-1': tasks['chapter-1'] });
    expect(result['chapter-1']).toBe(tasks['chapter-1']);
  });

  test('preserves the task map reference when the chapter snapshot is unchanged', () => {
    const tasks: ChapterAnalysisTaskMap = {
      'chapter-1': buildTask('chapter-1'),
    };

    expect(pruneAnalysisTasksForChapterSnapshot(tasks, [
      { id: 'chapter-1', content: 'kept content' },
    ])).toBe(tasks);
  });

  test('removes explicit and omitted no-task statuses from queried chapters', () => {
    const tasks: ChapterAnalysisTaskMap = {
      'chapter-1': buildTask('chapter-1'),
      'chapter-2': buildTask('chapter-2'),
    };

    const result = mergeAnalysisTaskStatusSnapshot(
      tasks,
      ['chapter-1', 'chapter-2'],
      { 'chapter-1': buildTask('chapter-1', 'none') },
    );

    expect(result).toEqual({});
  });

  test('allows a new pending task to replace an older completed task', () => {
    const completedTask = buildTask('chapter-1', 'completed', 'old-task');
    const pendingTask = buildTask('chapter-1', 'pending', 'new-task');
    const tasks = { 'chapter-1': completedTask };

    const result = mergeAnalysisTaskStatusSnapshot(
      tasks,
      ['chapter-1'],
      { 'chapter-1': pendingTask },
    );

    expect(result).toEqual({ 'chapter-1': pendingTask });
    expect(result).not.toBe(tasks);
  });

  test('preserves the task map and item references when statuses are unchanged', () => {
    const task = buildTask('chapter-1');
    const tasks = { 'chapter-1': task };

    const result = mergeAnalysisTaskStatusSnapshot(
      tasks,
      ['chapter-1'],
      { 'chapter-1': { ...task } },
    );

    expect(result).toBe(tasks);
    expect(result['chapter-1']).toBe(task);
  });
});
