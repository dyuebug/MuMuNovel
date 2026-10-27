import { expect, test } from '@playwright/test';

interface HarnessSnapshot {
  callbackScores: Array<number | null>;
  errors: string[];
  generatedAt: string | null;
  loading: boolean;
  metricsScore: number | null;
  profileVersion: string | null;
  requestKeys: string[];
}

interface HarnessModule {
  mountChapterQualityMetricsSessionHarness: () => void;
  readChapterQualityMetricsSessionHarness: () => HarnessSnapshot;
  rejectChapterQualityMetricsRequest: (requestKey: string, message: string) => void;
  resolveChapterQualityMetricsRequest: (requestKey: string, overallScore: number) => void;
  unmountChapterQualityMetricsSessionHarness: () => void;
  updateChapterQualityMetricsSessionHarness: (
    chapterId: string | null,
    refreshToken: number,
  ) => void;
}

const readSnapshot = (page: import('@playwright/test').Page) => page.evaluate(async () => {
  const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
  return module.readChapterQualityMetricsSessionHarness();
});

test.describe('chapter quality metrics session', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/login');
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.mountChapterQualityMetricsSessionHarness();
    });
    await expect.poll(() => readSnapshot(page)).toMatchObject({
      loading: true,
      requestKeys: ['chapter-a:1'],
    });
  });

  test.afterEach(async ({ page }) => {
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.unmountChapterQualityMetricsSessionHarness();
    });
  });

  test('loads metrics, profile summary, and generated time for the active chapter', async ({ page }) => {
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.resolveChapterQualityMetricsRequest('chapter-a:1', 81);
    });

    await expect.poll(() => readSnapshot(page)).toEqual({
      callbackScores: [null, 81],
      errors: [],
      generatedAt: '2026-08-12T00:00:01.000Z',
      loading: false,
      metricsScore: 81,
      profileVersion: 'profile-81',
      requestKeys: ['chapter-a:1'],
    });
  });

  test('clears visible metrics immediately and ignores a stale response after chapter switch', async ({ page }) => {
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.updateChapterQualityMetricsSessionHarness('chapter-b', 0);
    });
    await expect.poll(() => readSnapshot(page)).toMatchObject({
      loading: true,
      metricsScore: null,
      profileVersion: null,
      requestKeys: ['chapter-a:1', 'chapter-b:1'],
    });

    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.resolveChapterQualityMetricsRequest('chapter-a:1', 42);
    });
    await expect.poll(() => readSnapshot(page)).toMatchObject({
      loading: true,
      metricsScore: null,
      profileVersion: null,
    });

    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.resolveChapterQualityMetricsRequest('chapter-b:1', 88);
    });
    await expect.poll(() => readSnapshot(page)).toMatchObject({
      callbackScores: [null, null, 88],
      loading: false,
      metricsScore: 88,
      profileVersion: 'profile-88',
    });
  });

  test('keeps current metrics visible while refreshing the same chapter', async ({ page }) => {
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.resolveChapterQualityMetricsRequest('chapter-a:1', 76);
    });
    await expect.poll(() => readSnapshot(page)).toMatchObject({
      loading: false,
      metricsScore: 76,
    });

    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.updateChapterQualityMetricsSessionHarness('chapter-a', 1);
    });
    await expect.poll(() => readSnapshot(page)).toMatchObject({
      loading: true,
      metricsScore: 76,
      profileVersion: 'profile-76',
      requestKeys: ['chapter-a:1', 'chapter-a:2'],
    });

    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.resolveChapterQualityMetricsRequest('chapter-a:2', 84);
    });
    await expect.poll(() => readSnapshot(page)).toMatchObject({
      callbackScores: [null, 76, 84],
      loading: false,
      metricsScore: 84,
      profileVersion: 'profile-84',
    });
  });

  test('clears the active session and reports a current request failure', async ({ page }) => {
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.rejectChapterQualityMetricsRequest('chapter-a:1', 'quality endpoint failed');
    });

    await expect.poll(() => readSnapshot(page)).toEqual({
      callbackScores: [null, null],
      errors: ['quality endpoint failed'],
      generatedAt: null,
      loading: false,
      metricsScore: null,
      profileVersion: null,
      requestKeys: ['chapter-a:1'],
    });
  });

  test('clears metrics when the editor context closes and ignores the retired request', async ({ page }) => {
    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.resolveChapterQualityMetricsRequest('chapter-a:1', 79);
    });
    await expect.poll(() => readSnapshot(page)).toMatchObject({
      callbackScores: [null, 79],
      loading: false,
      metricsScore: 79,
    });

    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.updateChapterQualityMetricsSessionHarness('chapter-a', 1);
    });
    await expect.poll(() => readSnapshot(page)).toMatchObject({
      loading: true,
      requestKeys: ['chapter-a:1', 'chapter-a:2'],
    });

    await page.evaluate(async () => {
      const module = await import('/e2e/fixtures/chapterQualityMetricsSessionHarness.tsx') as HarnessModule;
      module.updateChapterQualityMetricsSessionHarness(null, 1);
      module.rejectChapterQualityMetricsRequest('chapter-a:2', 'retired request failed');
    });

    await expect.poll(() => readSnapshot(page)).toEqual({
      callbackScores: [null, 79, null],
      errors: [],
      generatedAt: null,
      loading: false,
      metricsScore: null,
      profileVersion: null,
      requestKeys: ['chapter-a:1', 'chapter-a:2'],
    });
  });
});
