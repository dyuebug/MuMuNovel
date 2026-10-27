export interface PendingOperationTracker {
  begin: () => () => void;
  invalidateAll: () => void;
}

export interface KeyedPendingOperationTracker<Key> {
  begin: (key: Key) => () => void;
  invalidateAll: () => void;
}

export const createPendingOperationTracker = (
  onPendingChange: (pending: boolean) => void,
): PendingOperationTracker => {
  let generation = 0;
  let pendingCount = 0;

  const begin = () => {
    const operationGeneration = generation;
    pendingCount += 1;
    if (pendingCount === 1) {
      onPendingChange(true);
    }

    let finished = false;
    return () => {
      if (finished) {
        return;
      }
      finished = true;
      if (operationGeneration !== generation) {
        return;
      }

      pendingCount = Math.max(0, pendingCount - 1);
      if (pendingCount === 0) {
        onPendingChange(false);
      }
    };
  };

  const invalidateAll = () => {
    generation += 1;
    pendingCount = 0;
  };

  return { begin, invalidateAll };
};

export const createKeyedPendingOperationTracker = <Key>(
  onPendingKeysChange: (pendingKeys: ReadonlySet<Key>) => void,
): KeyedPendingOperationTracker<Key> => {
  let generation = 0;
  const pendingCounts = new Map<Key, number>();

  const publish = () => {
    onPendingKeysChange(new Set(pendingCounts.keys()));
  };

  const begin = (key: Key) => {
    const operationGeneration = generation;
    const currentCount = pendingCounts.get(key) ?? 0;
    pendingCounts.set(key, currentCount + 1);
    if (currentCount === 0) {
      publish();
    }

    let finished = false;
    return () => {
      if (finished) {
        return;
      }
      finished = true;
      if (operationGeneration !== generation) {
        return;
      }

      const nextCount = Math.max(0, (pendingCounts.get(key) ?? 0) - 1);
      if (nextCount > 0) {
        pendingCounts.set(key, nextCount);
        return;
      }
      pendingCounts.delete(key);
      publish();
    };
  };

  const invalidateAll = () => {
    generation += 1;
    if (pendingCounts.size === 0) {
      return;
    }
    pendingCounts.clear();
    publish();
  };

  return { begin, invalidateAll };
};
