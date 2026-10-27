import { useEffect, useRef, useState } from 'react';

import type { StoryCreationSnapshot } from '../../../utils/storyCreationDraft';

export interface StoryCreationRestoreContext {
  isCancelled: () => boolean;
  setSnapshots: (snapshots: StoryCreationSnapshot[]) => void;
}

interface UseStoryCreationPersistenceSessionOptions {
  active: boolean;
  restoreDraft: (context: StoryCreationRestoreContext) => Promise<void>;
  persistDraft: () => void;
  sessionKey: string | null;
}

export function useStoryCreationPersistenceSession({
  active,
  restoreDraft,
  persistDraft,
  sessionKey,
}: UseStoryCreationPersistenceSessionOptions) {
  const [snapshots, setSnapshots] = useState<StoryCreationSnapshot[]>([]);
  const [restoredGeneration, setRestoredGeneration] = useState(0);
  const restoreGenerationRef = useRef(0);
  const persistDraftRef = useRef(persistDraft);
  persistDraftRef.current = persistDraft;

  useEffect(() => {
    restoreGenerationRef.current += 1;
    const restoreGeneration = restoreGenerationRef.current;
    setRestoredGeneration(0);
    setSnapshots([]);

    if (!active) {
      return () => {
        restoreGenerationRef.current += 1;
      };
    }

    const isCancelled = () => restoreGenerationRef.current !== restoreGeneration;
    void restoreDraft({ isCancelled, setSnapshots })
      .then(() => {
        if (!isCancelled()) {
          setRestoredGeneration(restoreGeneration);
        }
      })
      .catch((error: unknown) => {
        if (!isCancelled()) {
          console.error('Failed to restore story creation persistence session.', error);
        }
      });

    return () => {
      restoreGenerationRef.current += 1;
    };
  }, [active, restoreDraft, sessionKey]);

  useEffect(() => {
    if (
      !active
      || restoredGeneration === 0
      || restoredGeneration !== restoreGenerationRef.current
    ) {
      return;
    }
    persistDraftRef.current();
  }, [active, persistDraft, restoredGeneration, sessionKey]);

  return {
    setSnapshots,
    snapshots,
  };
}
