import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  isNovelAutopilotDataTaskType,
  toNovelAutopilotBackgroundTaskUpdate,
} from '../src/features/novel-autopilot/backgroundTaskSync';
import { selectCompletedNovelAutopilotDataTaskRefreshSignature } from '../src/features/novel-autopilot/projectDataTaskRefresh';
import type { TrackedBackgroundTask } from '../src/store/backgroundTasks';

const createTrackedTask = (
  taskId: string,
  taskType: string,
  projectId = 'project-1',
): TrackedBackgroundTask => ({
  taskId,
  taskType,
  projectId,
  status: 'completed',
  progress: 100,
  message: 'completed',
  createdAt: 1,
  updatedAt: 2,
  completedAt: 2,
});

test.describe('novel autopilot background task synchronization', () => {
  test('projects a run response task into the shared background task contract', () => {
    expect(toNovelAutopilotBackgroundTaskUpdate(' project-1 ', {
      task_id: ' task-1 ',
      task_type: 'novel_book_autopilot',
      status: 'pending',
      progress: 12,
      message: '正在生成章节',
    })).toEqual({
      task_id: 'task-1',
      task_type: 'novel_book_autopilot',
      project_id: 'project-1',
      status: 'pending',
      progress: 12,
      message: '正在生成章节',
      execution_mode: 'auto',
      workflow_scope: 'novel_book_autopilot',
    });
  });

  test('rejects incomplete summaries and does not trust unknown statuses', () => {
    expect(toNovelAutopilotBackgroundTaskUpdate('', {
      task_id: 'task-1',
      task_type: 'novel_book_autopilot',
      status: 'pending',
      progress: 0,
      message: null,
    })).toBeNull();
    expect(toNovelAutopilotBackgroundTaskUpdate('project-1', null)).toBeNull();

    const update = toNovelAutopilotBackgroundTaskUpdate('project-1', {
      task_id: 'task-1',
      task_type: null,
      status: 'unexpected',
      progress: null,
      message: null,
    });
    expect(update).toMatchObject({
      task_id: 'task-1',
      task_type: 'novel_book_autopilot',
      project_id: 'project-1',
    });
    expect(update?.status).toBeUndefined();
    expect(toNovelAutopilotBackgroundTaskUpdate('project-1', {
      task_id: 'task-2',
      task_type: 'novel_autopilot',
      status: 'completed',
      progress: 100,
      message: 'legacy task type must not enter the autopilot scope',
    })).toBeNull();
  });

  test('selects only completed durable autopilot ticks for the current project', () => {
    expect(isNovelAutopilotDataTaskType('novel_book_autopilot')).toBe(true);
    expect(isNovelAutopilotDataTaskType('novel_autopilot')).toBe(false);

    const tasks = {
      action: createTrackedTask('action', 'novel_autopilot'),
      otherProject: createTrackedTask('other-project', 'novel_book_autopilot', 'project-2'),
      durableTick: createTrackedTask('durable-tick', 'novel_book_autopilot'),
    };

    expect(selectCompletedNovelAutopilotDataTaskRefreshSignature(tasks, 'project-1'))
      .toBe('durable-tick:2');
    expect(selectCompletedNovelAutopilotDataTaskRefreshSignature(tasks, 'missing-project'))
      .toBe('');
  });

  test('keeps task projection and cross-page refresh wired into their owners', async () => {
    const [
      commands,
      session,
      projectDetail,
      careers,
      characters,
      organizations,
      relationships,
      chapterAnalysis,
    ] = (
      await Promise.all([
        '../src/features/novel-autopilot/commands.ts',
        '../src/features/novel-autopilot/useNovelAutopilotRunSession.ts',
        '../src/pages/project-detail/ProjectDetailPage.tsx',
        '../src/pages/careers/CareersPage.tsx',
        '../src/pages/characters/CharactersPage.tsx',
        '../src/pages/organizations/OrganizationsPage.tsx',
        '../src/pages/relationships/RelationshipsPage.tsx',
        '../src/pages/chapter-analysis/ChapterAnalysisPage.tsx',
      ].map((path) => readFile(new URL(path, import.meta.url), 'utf8')))
    );

    expect(commands).toContain('syncNovelAutopilotBackgroundTaskSummary');
    expect(session).toContain('trackedBackgroundTaskApi');
    expect(projectDetail).toContain('useNovelAutopilotProjectDataSync');
    for (const source of [careers, characters, organizations, relationships, chapterAnalysis]) {
      expect(source).toContain('isNovelAutopilotDataTaskType');
    }
  });
});
