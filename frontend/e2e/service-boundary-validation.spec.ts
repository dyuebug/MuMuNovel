import { expect, test } from '@playwright/test';

import {
  hasForbiddenServiceFacadeImport,
  hasForbiddenServiceReverseImport,
  hasForbiddenStoreServiceImport,
  hasForbiddenStoreHooksFacadeImport,
  PROTECTED_SERVICE_FACADE_SOURCE_ROOTS,
} from '../scripts/service-boundary-rules.mjs';

test.describe('service boundary validation', () => {
  test('protects the complete application source tree', () => {
    expect(PROTECTED_SERVICE_FACADE_SOURCE_ROOTS).toEqual(['src']);
  });

  test('rejects protected-layer runtime imports from service facades', () => {
    expect(hasForbiddenServiceFacadeImport(
      "import { projectApi } from '../services/modularApi';",
    )).toBe(true);
    expect(hasForbiddenServiceFacadeImport(
      "const serviceApi = await import('../services/api');",
    )).toBe(true);
    expect(hasForbiddenServiceFacadeImport(
      "import serviceApi from '@/services/api';",
    )).toBe(true);
    expect(hasForbiddenServiceFacadeImport(
      "const serviceApi = await import('src/services/modularApi');",
    )).toBe(true);
  });

  test('allows direct module type imports', () => {
    expect(hasForbiddenServiceFacadeImport(
      "import type { Project } from '../services/modules/projects';",
    )).toBe(false);
  });

  test('ignores facade examples inside comments', () => {
    expect(hasForbiddenServiceFacadeImport(`
      // import { projectApi } from '../services/modularApi';
      /* import legacyApi from '../services/api'; */
    `)).toBe(false);
  });

  test('rejects the retired cross-feature store hooks facade', () => {
    expect(hasForbiddenStoreHooksFacadeImport(
      "import { useChapterSync } from '../store/hooks';",
    )).toBe(true);
    expect(hasForbiddenStoreHooksFacadeImport(
      "const hooks = await import('../../store/hooks');",
    )).toBe(true);
    expect(hasForbiddenStoreHooksFacadeImport(
      "import { useChapterSync } from './store/hooks';",
    )).toBe(true);
    expect(hasForbiddenStoreHooksFacadeImport(
      "const hooks = await import('@/store/hooks');",
    )).toBe(true);
    expect(hasForbiddenStoreHooksFacadeImport(
      "import hooks from 'src/store/hooks';",
    )).toBe(true);
    expect(hasForbiddenStoreHooksFacadeImport(
      "import { useChapterQueries } from '../features/chapters/queries';",
    )).toBe(false);
  });

  test('ignores retired store facade examples inside comments', () => {
    expect(hasForbiddenStoreHooksFacadeImport(`
      // import { useChapterSync } from '../store/hooks';
      /* const hooks = await import('../../store/hooks'); */
    `)).toBe(false);
  });

  test('rejects service dependencies from the Store layer', () => {
    expect(hasForbiddenStoreServiceImport(
      "import type { BackgroundTaskStatus } from '../services/modules/backgroundTaskTypes';",
    )).toBe(true);
    expect(hasForbiddenStoreServiceImport(
      "const service = await import('../../services/modules/backgroundTasks');",
    )).toBe(true);
    expect(hasForbiddenStoreServiceImport(
      "import type { BackgroundTaskUpsertInput } from '../types';",
    )).toBe(false);
  });

  test('rejects Store and Feature dependencies from the Service layer', () => {
    expect(hasForbiddenServiceReverseImport(
      "import { useStore } from '../../store';",
    )).toBe(true);
    expect(hasForbiddenServiceReverseImport(
      "import type { NovelRun } from '../../features/novel-autopilot/types';",
    )).toBe(true);
    expect(hasForbiddenServiceReverseImport(
      "const store = await import('@/store/backgroundTasks');",
    )).toBe(true);
    expect(hasForbiddenServiceReverseImport(
      "const feature = await import('src/features/chapters/trackedClient');",
    )).toBe(true);
    expect(hasForbiddenServiceReverseImport(
      "import type { BackgroundTaskUpsertInput } from '../../types';",
    )).toBe(false);
  });

  test('ignores Service reverse dependency examples inside comments', () => {
    expect(hasForbiddenServiceReverseImport(`
      // import { useStore } from '../../store';
      /* const feature = await import('../../features/chapters/trackedClient'); */
    `)).toBe(false);
  });
});
