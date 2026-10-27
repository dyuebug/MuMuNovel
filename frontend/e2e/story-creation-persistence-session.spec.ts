import { expect, test } from '@playwright/test';

interface HarnessModule {
  mountStoryCreationPersistenceSessionHarness: () => void;
  readStoryCreationPersistenceSessionHarness: () => {
    appliedKeys: string[];
    persistCalls: Array<{ key: string; value: string }>;
    snapshotIds: string[];
  };
  resolveStoryCreationPersistenceRestore: (key: string) => void;
  unmountStoryCreationPersistenceSessionHarness: () => void;
  updateStoryCreationPersistenceSessionHarness: (
    key: string,
    value: string,
    active?: boolean,
  ) => void;
}

const loadHarness = async (page: import('@playwright/test').Page) => page.evaluate(async () => {
  const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx');
  return Object.keys(module);
});

test.describe('story creation persistence session', () => {
  test.beforeEach(async ({ page }) => {
    await page.route('**/api/**', (route) => route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: '{}',
    }));
    await page.goto('/login');
    await loadHarness(page);
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      module.mountStoryCreationPersistenceSessionHarness();
    });
  });

  test.afterEach(async ({ page }) => {
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      module.unmountStoryCreationPersistenceSessionHarness();
    });
  });

  test('does not persist defaults before the active session restore completes', async ({ page }) => {
    await expect.poll(async () => page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      return module.readStoryCreationPersistenceSessionHarness();
    })).toEqual({ appliedKeys: [], persistCalls: [], snapshotIds: [] });

    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      module.resolveStoryCreationPersistenceRestore('chapter-a');
    });

    await expect.poll(async () => page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      return module.readStoryCreationPersistenceSessionHarness();
    })).toEqual({
      appliedKeys: ['chapter-a'],
      persistCalls: [{ key: 'chapter-a', value: 'draft-a' }],
      snapshotIds: ['chapter-a'],
    });
  });

  test('ignores a stale restore after switching the persistence key', async ({ page }) => {
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      module.updateStoryCreationPersistenceSessionHarness('chapter-b', 'draft-b');
      module.resolveStoryCreationPersistenceRestore('chapter-a');
    });

    await expect.poll(async () => page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      return module.readStoryCreationPersistenceSessionHarness();
    })).toEqual({ appliedKeys: [], persistCalls: [], snapshotIds: [] });

    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      module.resolveStoryCreationPersistenceRestore('chapter-b');
    });

    await expect.poll(async () => page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      return module.readStoryCreationPersistenceSessionHarness();
    })).toEqual({
      appliedKeys: ['chapter-b'],
      persistCalls: [{ key: 'chapter-b', value: 'draft-b' }],
      snapshotIds: ['chapter-b'],
    });
  });

  test('persists later draft changes without restoring the same session again', async ({ page }) => {
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      module.resolveStoryCreationPersistenceRestore('chapter-a');
    });
    await expect.poll(async () => page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      return module.readStoryCreationPersistenceSessionHarness().persistCalls;
    })).toEqual([{ key: 'chapter-a', value: 'draft-a' }]);

    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      module.updateStoryCreationPersistenceSessionHarness('chapter-a', 'draft-a-updated');
    });

    await expect.poll(async () => page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      return module.readStoryCreationPersistenceSessionHarness();
    })).toEqual({
      appliedKeys: ['chapter-a'],
      persistCalls: [
        { key: 'chapter-a', value: 'draft-a' },
        { key: 'chapter-a', value: 'draft-a-updated' },
      ],
      snapshotIds: ['chapter-a'],
    });
  });

  test('clears the previous session snapshots while the next restore is pending', async ({ page }) => {
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      module.resolveStoryCreationPersistenceRestore('chapter-a');
    });
    await expect.poll(async () => page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      return module.readStoryCreationPersistenceSessionHarness().snapshotIds;
    })).toEqual(['chapter-a']);

    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      module.updateStoryCreationPersistenceSessionHarness('chapter-b', 'draft-b');
    });

    await expect.poll(async () => page.evaluate(async () => {
      const module = await import('/e2e/fixtures/storyCreationPersistenceSessionHarness.tsx') as HarnessModule;
      return module.readStoryCreationPersistenceSessionHarness();
    })).toEqual({
      appliedKeys: ['chapter-a'],
      persistCalls: [{ key: 'chapter-a', value: 'draft-a' }],
      snapshotIds: [],
    });
  });
});
