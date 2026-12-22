import { expect, test } from '@playwright/test';

import {
  createChapterPageRefresh,
  refreshChapterProjectPageData,
  refreshSingleChapterGenerationData,
} from '../src/features/chapters/workflows/generationDataRefresh';

test('coalesces same-project refreshes without blocking the next project', async () => {
  const refresh = createChapterPageRefresh();
  const calls: string[] = [];
  let finishFirst!: () => void;
  let finishSecond!: () => void;
  const first = refresh('first', () => new Promise<void>((resolve) => {
    calls.push('first');
    finishFirst = resolve;
  }));
  const unexpected = async () => { throw new Error('duplicate request'); };
  expect(refresh('first', unexpected)).toBe(first);
  const second = refresh('second', () => new Promise<void>((resolve) => {
    calls.push('second');
    finishSecond = resolve;
  }));
  expect(calls).toEqual(['first', 'second']);
  finishFirst();
  await first;
  expect(refresh('second', unexpected)).toBe(second);
  finishSecond();
  await second;
  await expect(refresh('second', async () => undefined)).resolves.toBeUndefined();
});

test('allows another refresh after the previous one fails', async () => {
  const refresh = createChapterPageRefresh();
  await expect(refresh('first', async () => { throw new Error('offline'); })).rejects.toThrow('offline');
  await expect(refresh('first', async () => undefined)).resolves.toBeUndefined();
});

test.describe('single chapter generation data refresh', () => {
  test('refreshes project and chapters before synchronizing chapter analysis', async () => {
    const calls: string[] = [];
    const latestChapters = [{ id: 'chapter-1', content: '最新正文' }];

    await refreshChapterProjectPageData('project-1', {
      refreshChapters: async (projectId) => {
        calls.push(`chapters:${projectId}`);
        return latestChapters;
      },
      refreshProject: async (projectId) => {
        calls.push(`project:${projectId}`);
      },
      refreshAnalysis: async (chapters) => {
        calls.push(`analysis:${chapters[0]?.content}`);
      },
    });

    expect(calls).toEqual([
      'chapters:project-1',
      'project:project-1',
      'analysis:最新正文',
    ]);
  });

  test('refreshes analysis from the latest chapters when the project refresh fails', async () => {
    const calls: string[] = [];
    const latestChapters = [{ id: 'chapter-1', content: 'latest content' }];

    await expect(refreshChapterProjectPageData('project-1', {
      refreshChapters: async (projectId) => {
        calls.push(`chapters:${projectId}`);
        return latestChapters;
      },
      refreshProject: async (projectId) => {
        calls.push(`project:${projectId}`);
        throw new Error('project refresh failed');
      },
      refreshAnalysis: async (chapters) => {
        calls.push(`analysis:${chapters[0]?.content}`);
      },
    })).rejects.toThrow('Failed to refresh chapter project page data');

    expect(calls).toEqual([
      'chapters:project-1',
      'project:project-1',
      'analysis:latest content',
    ]);
  });

  test('does not refresh analysis from stale input when the chapter refresh fails', async () => {
    const calls: string[] = [];

    await expect(refreshChapterProjectPageData('project-1', {
      refreshChapters: async (projectId) => {
        calls.push(`chapters:${projectId}`);
        throw new Error('chapter refresh failed');
      },
      refreshProject: async (projectId) => {
        calls.push(`project:${projectId}`);
      },
      refreshAnalysis: async () => {
        calls.push('analysis');
      },
    })).rejects.toThrow('Failed to refresh chapter project page data');

    expect(calls).toEqual([
      'chapters:project-1',
      'project:project-1',
    ]);
  });

  test('reports project and analysis refresh failures together', async () => {
    const calls: string[] = [];
    let capturedError: unknown;

    try {
      await refreshChapterProjectPageData('project-1', {
        refreshChapters: async (projectId) => {
          calls.push(`chapters:${projectId}`);
          return [{ id: 'chapter-1' }];
        },
        refreshProject: async (projectId) => {
          calls.push(`project:${projectId}`);
          throw new Error('project refresh failed');
        },
        refreshAnalysis: async () => {
          calls.push('analysis');
          throw new Error('analysis refresh failed');
        },
      });
    } catch (error) {
      capturedError = error;
    }

    expect(calls).toEqual([
      'chapters:project-1',
      'project:project-1',
      'analysis',
    ]);
    expect(capturedError).toBeInstanceOf(AggregateError);
    expect((capturedError as AggregateError).errors).toEqual([
      expect.objectContaining({ message: 'project refresh failed' }),
      expect.objectContaining({ message: 'analysis refresh failed' }),
    ]);
  });

  test('refreshes chapters and project for the captured project id', async () => {
    const calls: string[] = [];

    await refreshSingleChapterGenerationData('project-1', {
      refreshChapters: async (projectId) => {
        calls.push(`chapters:${projectId}`);
      },
      refreshProject: async (projectId) => {
        calls.push(`project:${projectId}`);
      },
    });

    expect(calls).toEqual(['chapters:project-1', 'project:project-1']);
  });

  test('does not issue an unscoped project refresh when the project id is absent', async () => {
    const calls: string[] = [];

    await refreshSingleChapterGenerationData(undefined, {
      refreshChapters: async (projectId) => {
        calls.push(`chapters:${String(projectId)}`);
      },
      refreshProject: async (projectId) => {
        calls.push(`project:${projectId}`);
      },
    });

    expect(calls).toEqual(['chapters:undefined']);
  });

  test('starts both refreshes and reports a refresh failure', async () => {
    const calls: string[] = [];

    await expect(refreshSingleChapterGenerationData('project-1', {
      refreshChapters: async (projectId) => {
        calls.push(`chapters:${projectId}`);
        throw new Error('chapter refresh failed');
      },
      refreshProject: async (projectId) => {
        calls.push(`project:${projectId}`);
      },
    })).rejects.toThrow('chapter refresh failed');

    expect(calls).toEqual(['chapters:project-1', 'project:project-1']);
  });
});
