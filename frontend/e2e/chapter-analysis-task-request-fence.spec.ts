import { expect, test } from '@playwright/test';

import { createChapterAnalysisTaskRequestFence } from '../src/features/chapters/analysisTaskRequestFence';

test.describe('chapter analysis task request fence', () => {
  test('keeps unaffected chapters from an older batch response', () => {
    const fence = createChapterAnalysisTaskRequestFence();
    fence.reset('project-a');
    const batchTicket = fence.begin('project-a', ['chapter-1', 'chapter-2']);
    const singleTicket = fence.begin('project-a', ['chapter-1']);

    expect(fence.filterCurrentItems(batchTicket, {
      'chapter-1': 'stale-running',
      'chapter-2': 'current-completed',
    })).toEqual({
      'chapter-2': 'current-completed',
    });
    expect(fence.filterCurrentItems(singleTicket, {
      'chapter-1': 'current-completed',
    })).toEqual({
      'chapter-1': 'current-completed',
    });
  });

  test('invalidates every old ticket after a project owner reset', () => {
    const fence = createChapterAnalysisTaskRequestFence();
    fence.reset('project-a');
    const firstProjectATicket = fence.begin('project-a', ['chapter-1']);

    fence.reset('project-b');
    expect(fence.filterCurrentChapterIds(firstProjectATicket)).toEqual([]);

    fence.reset('project-a');
    const secondProjectATicket = fence.begin('project-a', ['chapter-1']);
    expect(fence.filterCurrentChapterIds(firstProjectATicket)).toEqual([]);
    expect(fence.filterCurrentChapterIds(secondProjectATicket)).toEqual(['chapter-1']);
  });

  test('allows a local authoritative update to supersede an in-flight request', () => {
    const fence = createChapterAnalysisTaskRequestFence();
    fence.reset('project-a');
    const staleRequest = fence.begin('project-a', ['chapter-1']);

    fence.begin('project-a', ['chapter-1']);

    expect(fence.filterCurrentChapterIds(staleRequest)).toEqual([]);
  });
});
