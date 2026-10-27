import type { Page, Route } from '@playwright/test';

export const fulfillJson = async (route: Route, body: unknown, status = 200) => {
  await route.fulfill({
    status,
    contentType: 'application/json; charset=utf-8',
    body: JSON.stringify(body),
  });
};

export const seedCompletedTask = async (
  page: Page,
  task: {
    checkpoint?: Record<string, unknown>;
    projectId: string;
    taskId: string;
    taskType: string;
  },
) => {
  const now = Date.now();
  await page.addInitScript(({ persistedTask, updatedAt }) => {
    localStorage.clear();
    sessionStorage.clear();
    localStorage.setItem('announcement_hide_forever', 'true');
    localStorage.setItem('background-task-store', JSON.stringify({
      state: {
        tasks: {
          [persistedTask.taskId]: {
            taskId: persistedTask.taskId,
            taskType: persistedTask.taskType,
            projectId: persistedTask.projectId,
            status: 'completed',
            progress: 100,
            message: 'completed',
            checkpoint: persistedTask.checkpoint,
            createdAt: updatedAt - 1000,
            updatedAt,
            completedAt: updatedAt,
          },
        },
      },
      version: 0,
    }));
  }, { persistedTask: task, updatedAt: now });
};

export const installCompletedTaskProjectShellMocks = async (page: Page, projectId: string) => {
  let projectRequests = 0;

  await page.route('**/api/**', async (route) => {
    await fulfillJson(route, {});
  });
  await page.route('**/api/auth/user', async (route) => {
    await fulfillJson(route, {
      id: 'completed-task-refresh-user',
      username: 'completed-task-refresh-user',
      is_admin: true,
    });
  });
  await page.route(`**/api/projects/${projectId}`, async (route) => {
    projectRequests += 1;
    await fulfillJson(route, {
      id: projectId,
      title: 'Completed task refresh project',
      description: '',
      theme: 'integration',
      genre: 'fantasy',
      target_words: 10000,
      current_words: 0,
      status: 'writing',
      wizard_status: 'completed',
      wizard_step: 4,
      outline_mode: 'one-to-many',
      chapter_count: 0,
      character_count: 0,
      created_at: '2026-08-12T00:00:00Z',
      updated_at: '2026-08-12T00:00:00Z',
    });
  });
  await page.route(`**/api/projects/${projectId}/workflow-state`, async (route) => {
    await fulfillJson(route, {
      schema_version: 1,
      project_id: projectId,
      phase: 'writing',
      allowed_transitions: [],
      can_rollback: true,
      suggested_next_phase: null,
      updated_at: '2026-08-12T00:00:00Z',
      source: 'projects.status',
    });
  });
  await page.route('**/api/projects', async (route) => {
    await fulfillJson(route, []);
  });
  await page.route('**/api/background-tasks?**', async (route) => {
    await fulfillJson(route, { total: 0, items: [] });
  });
  await page.route('**/api/chapters/batch-generate/active-tasks?**', async (route) => {
    await fulfillJson(route, { total: 0, items: [] });
  });

  return {
    counts: () => ({ projectRequests }),
  };
};
