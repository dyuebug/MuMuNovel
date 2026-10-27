import { expect, test } from '@playwright/test';

import { createChapterGenerationRuntimePort } from '../src/features/chapters/workflows/generationRuntimePortFactory';

test.describe('chapter generation runtime port factory', () => {
  test('delegates task operations and normalizes chapter data at the adapter boundary', async () => {
    const calls: string[] = [];
    const candidate = { content: '候选正文', content_preview: '候选预览' };
    const port = createChapterGenerationRuntimePort({
      createTask: async (chapterId, payload, projectId) => {
        calls.push(`create:${chapterId}:${projectId}:${payload.target_word_count}`);
        return {
          task_id: 'task-1',
          chapter_id: chapterId,
          status: 'pending',
          message: 'created',
        };
      },
      getTaskStatus: async (taskId, projectId) => {
        calls.push(`status:${taskId}:${projectId}`);
        return {
          batch_id: taskId,
          status: 'running',
          total: 1,
          completed: 0,
        };
      },
      getChapter: async (chapterId) => {
        calls.push(`chapter:${chapterId}`);
        return { content: chapterId === 'chapter-empty' ? null : '正式正文' };
      },
      getCandidateDraft: async (chapterId) => {
        calls.push(`candidate:${chapterId}`);
        return { candidate_draft: candidate };
      },
      fetchStream: async () => new Response(null, { status: 204 }),
      wait: async () => undefined,
      getTrackedCancellationMessage: (taskId) => `cancel:${taskId}`,
      scheduleRefresh: (callback) => callback(),
    });

    await port.createTask('chapter-1', { target_word_count: 2200 }, 'project-1');
    await port.getTaskStatus('task-1', 'project-1');

    expect(await port.getChapterContent('chapter-1')).toBe('正式正文');
    expect(await port.getChapterContent('chapter-empty')).toBe('');
    expect(await port.getCandidateDraftContent('chapter-1')).toBe(candidate);
    expect(await port.getTrackedCancellationMessage('task-1')).toBe('cancel:task-1');
    expect(calls).toEqual([
      'create:chapter-1:project-1:2200',
      'status:task-1:project-1',
      'chapter:chapter-1',
      'chapter:chapter-empty',
      'candidate:chapter-1',
    ]);
  });
});
