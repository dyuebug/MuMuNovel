/* eslint-disable react-refresh/only-export-components */
import { useCallback, useState } from 'react';
import { flushSync } from 'react-dom';
import { createRoot, type Root } from 'react-dom/client';

import { useStoryCreationPersistenceSession } from '../../src/features/chapters/hooks/useStoryCreationPersistenceSession';
import type { StoryCreationSnapshot } from '../../src/utils/storyCreationDraft';

interface DeferredRestore {
  promise: Promise<void>;
  resolve: () => void;
}

interface HarnessSnapshot {
  appliedKeys: string[];
  persistCalls: Array<{ key: string; value: string }>;
  snapshotIds: string[];
}

const deferredRestores = new Map<string, DeferredRestore>();
const appliedKeys: string[] = [];
const persistCalls: Array<{ key: string; value: string }> = [];
let root: Root | null = null;
let updateHarness: ((key: string, value: string, active?: boolean) => void) | null = null;
let latestSnapshotIds: string[] = [];

const getDeferredRestore = (key: string) => {
  const existing = deferredRestores.get(key);
  if (existing) {
    return existing;
  }
  let resolve = () => undefined;
  const promise = new Promise<void>((resolvePromise) => {
    resolve = resolvePromise;
  });
  const deferred = { promise, resolve };
  deferredRestores.set(key, deferred);
  return deferred;
};

const buildSnapshot = (key: string): StoryCreationSnapshot => ({
  id: key,
  scope: 'single',
  createdAt: '2026-08-12T00:00:00.000Z',
  reason: 'manual',
  label: key,
  storyCreationBriefDraft: key,
  beatPlannerDraft: {
    openingHook: '',
    chapterGoal: '',
    conflictPressure: '',
    turningPoint: '',
    endingHook: '',
  },
  sceneOutlineDraft: {
    openingScene: '',
    developmentScene: '',
    turningScene: '',
    closingScene: '',
  },
  isBriefCustomized: true,
  isBeatPlannerCustomized: false,
  isSceneOutlineCustomized: false,
});

function Harness() {
  const [configuration, setConfiguration] = useState({
    active: true,
    key: 'chapter-a',
    value: 'draft-a',
  });
  updateHarness = (key, value, active = true) => {
    setConfiguration({ active, key, value });
  };

  const restoreDraft = useCallback(async ({ isCancelled, setSnapshots }: {
    isCancelled: () => boolean;
    setSnapshots: (snapshots: StoryCreationSnapshot[]) => void;
  }) => {
    await getDeferredRestore(configuration.key).promise;
    if (!isCancelled()) {
      appliedKeys.push(configuration.key);
      setSnapshots([buildSnapshot(configuration.key)]);
    }
  }, [configuration.key]);

  const persistDraft = useCallback(() => {
    persistCalls.push({ key: configuration.key, value: configuration.value });
  }, [configuration.key, configuration.value]);

  const { snapshots } = useStoryCreationPersistenceSession({
    active: configuration.active,
    sessionKey: configuration.key,
    restoreDraft,
    persistDraft,
  });
  latestSnapshotIds = snapshots.map((snapshot) => snapshot.id);
  return null;
}

export function mountStoryCreationPersistenceSessionHarness() {
  deferredRestores.clear();
  appliedKeys.splice(0);
  persistCalls.splice(0);
  latestSnapshotIds = [];
  const container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
  root.render(<Harness />);
}

export function updateStoryCreationPersistenceSessionHarness(
  key: string,
  value: string,
  active = true,
) {
  flushSync(() => {
    updateHarness?.(key, value, active);
  });
}

export function resolveStoryCreationPersistenceRestore(key: string) {
  getDeferredRestore(key).resolve();
}

export function readStoryCreationPersistenceSessionHarness(): HarnessSnapshot {
  return {
    appliedKeys: [...appliedKeys],
    persistCalls: [...persistCalls],
    snapshotIds: [...latestSnapshotIds],
  };
}

export function unmountStoryCreationPersistenceSessionHarness() {
  root?.unmount();
  root = null;
  updateHarness = null;
}
