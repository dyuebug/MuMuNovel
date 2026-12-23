import { expect, test } from '@playwright/test';

import {
  loadChapterWritingStyles,
} from '../src/pages/chapters/helpers/writingStyleLoad';
import { createProjectWritingStyleCache } from '../src/services/projectWritingStyleCache';
import type { WritingStyle } from '../src/types';

type OwnerState = {
  selectedStyleId?: number;
  styles: WritingStyle[];
};

const style = (id: number, name: string, isDefault = false): WritingStyle => ({
  id,
  user_id: null,
  name,
  style_type: 'preset',
  prompt_content: `${name} prompt`,
  is_default: isDefault,
  order_index: id,
  created_at: '2026-08-14T00:00:00Z',
  updated_at: '2026-08-14T00:00:00Z',
});

const normalizeStyles = (styles: WritingStyle[]): WritingStyle[] => styles;
const areStylesEqual = (left: WritingStyle[], right: WritingStyle[]): boolean => (
  left.length === right.length && left.every((item, index) => item.id === right[index]?.id)
);

function createDeferred<T>(): {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason: unknown) => void;
} {
  let resolvePromise: ((value: T) => void) | undefined;
  let rejectPromise: ((reason: unknown) => void) | undefined;
  const promise = new Promise<T>((resolve, reject) => {
    resolvePromise = resolve;
    rejectPromise = reject;
  });

  return {
    promise,
    resolve: (value) => resolvePromise?.(value),
    reject: (reason) => rejectPromise?.(reason),
  };
}

function createHarness() {
  const cache = createProjectWritingStyleCache();

  const loadForOwner = ({
    projectId,
    owner,
    isOwnerActive,
    loadProjectStyles,
    reportLoadError = () => undefined,
  }: {
    projectId: string;
    owner: OwnerState;
    isOwnerActive: () => boolean;
    loadProjectStyles: (projectId: string) => Promise<{ styles: WritingStyle[] }>;
    reportLoadError?: (error: unknown) => void;
  }) => loadChapterWritingStyles({
    projectId,
    setWritingStyles: (value) => {
      owner.styles = typeof value === 'function' ? value(owner.styles) : value;
    },
    setSelectedStyleId: (value) => {
      owner.selectedStyleId = typeof value === 'function' ? value(owner.selectedStyleId) : value;
    },
    normalizeWritingStyleOptions: normalizeStyles,
    areWritingStylesEqual: areStylesEqual,
    isOwnerActive,
    loadProjectStyles,
    loadCachedStyles: cache.load,
    reportLoadError,
  });

  return { cache, loadForOwner };
}

test.describe('chapter writing style load coordination', () => {
  test('shares one project request and projects the result to every active owner', async () => {
    const deferred = createDeferred<{ styles: WritingStyle[] }>();
    const firstOwner: OwnerState = { styles: [] };
    const secondOwner: OwnerState = { styles: [] };
    const { loadForOwner } = createHarness();
    let loadCount = 0;
    const loadProjectStyles = async () => {
      loadCount += 1;
      return deferred.promise;
    };

    const first = loadForOwner({
      projectId: 'project-1',
      owner: firstOwner,
      isOwnerActive: () => true,
      loadProjectStyles,
    });
    const second = loadForOwner({
      projectId: 'project-1',
      owner: secondOwner,
      isOwnerActive: () => true,
      loadProjectStyles,
    });

    expect(loadCount).toBe(1);
    deferred.resolve({ styles: [style(1, 'Shared', true)] });
    await Promise.all([first, second]);

    expect(firstOwner).toMatchObject({ selectedStyleId: 1, styles: [{ id: 1 }] });
    expect(secondOwner).toMatchObject({ selectedStyleId: 1, styles: [{ id: 1 }] });
  });

  test('caches a late response without projecting it to a different project owner', async () => {
    const deferredA = createDeferred<{ styles: WritingStyle[] }>();
    const pageOwner: OwnerState = { styles: [] };
    const { cache, loadForOwner } = createHarness();
    let activeProjectId = 'project-a';

    const loadingA = loadForOwner({
      projectId: 'project-a',
      owner: pageOwner,
      isOwnerActive: () => activeProjectId === 'project-a',
      loadProjectStyles: async () => deferredA.promise,
    });
    activeProjectId = 'project-b';
    deferredA.resolve({ styles: [style(1, 'Project A', true)] });
    await loadingA;

    expect(pageOwner).toEqual({ styles: [] });
    expect(cache.get('project-a')?.styles[0]?.name).toBe('Project A');

    activeProjectId = 'project-a';
    await loadForOwner({
      projectId: 'project-a',
      owner: pageOwner,
      isOwnerActive: () => activeProjectId === 'project-a',
      loadProjectStyles: async () => {
        throw new Error('cached project should not reload');
      },
    });

    expect(pageOwner).toMatchObject({ selectedStyleId: 1, styles: [{ name: 'Project A' }] });
  });

  test('reports a shared failure once, releases the flight, and allows retry', async () => {
    const owner: OwnerState = { styles: [] };
    const { loadForOwner } = createHarness();
    const failure = new Error('style load failed');
    let loadCount = 0;
    let reportCount = 0;
    const loadProjectStyles = async () => {
      loadCount += 1;
      if (loadCount === 1) {
        throw failure;
      }
      return { styles: [style(2, 'Recovered', true)] };
    };
    const reportLoadError = (error: unknown) => {
      expect(error).toBe(failure);
      reportCount += 1;
    };

    await Promise.all([
      loadForOwner({
        projectId: 'project-1',
        owner,
        isOwnerActive: () => true,
        loadProjectStyles,
        reportLoadError,
      }),
      loadForOwner({
        projectId: 'project-1',
        owner,
        isOwnerActive: () => true,
        loadProjectStyles,
        reportLoadError,
      }),
    ]);

    expect(reportCount).toBe(1);
    await loadForOwner({
      projectId: 'project-1',
      owner,
      isOwnerActive: () => true,
      loadProjectStyles,
      reportLoadError,
    });

    expect(loadCount).toBe(2);
    expect(owner).toMatchObject({ selectedStyleId: 2, styles: [{ name: 'Recovered' }] });
  });
});
