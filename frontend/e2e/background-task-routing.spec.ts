import { expect, test } from '@playwright/test';

import type { TrackedBackgroundTask } from '../src/store/backgroundTaskModel';
import {
  getBackgroundTaskDestination,
  getTaskDestination,
} from '../src/utils/backgroundTaskRouting';

const buildTask = (
  taskType: string,
  projectId: string | null = 'project-1',
): TrackedBackgroundTask => ({
  taskId: `${taskType}-task`,
  taskType,
  projectId: projectId ?? undefined,
  status: 'completed',
  progress: 100,
  message: '',
  createdAt: 1,
  updatedAt: 2,
});

test.describe('background task routing', () => {
  test('uses the canonical project destination for each routed task family', () => {
    const cases = [
      ['careers_generate_system', '/project/project-1/careers'],
      ['character_generate', '/project/project-1/characters'],
      ['organization_generate', '/project/project-1/organizations'],
      ['world_regenerate', '/project/project-1/world-setting'],
      ['outline_expand', '/project/project-1/outline'],
      ['chapter_single_generate', '/project/project-1/chapters'],
      ['polish_text', '/project/project-1'],
    ] as const;

    cases.forEach(([taskType, expected]) => {
      expect(getBackgroundTaskDestination(taskType, 'project-1', `${taskType}-task`))
        .toBe(expected);
    });
  });

  test('keeps the task object API delegated to the canonical router', () => {
    const tasks = [
      buildTask('organization_generate'),
      buildTask('world_regenerate'),
      buildTask('outline_batch_expand'),
      buildTask('inspiration_generate_options', null),
    ];

    tasks.forEach((task) => {
      expect(getTaskDestination(task)).toBe(getBackgroundTaskDestination(
        task.taskType,
        task.projectId,
        task.taskId,
      ));
    });
    expect(getTaskDestination(tasks[3]))
      .toBe('/inspiration?task_id=inspiration_generate_options-task');
  });
});
