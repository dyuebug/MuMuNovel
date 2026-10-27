export interface KeyedLatestRequestTicket {
  isCurrent: () => boolean;
}

export interface KeyedLatestRequestFence<Key> {
  begin: (key: Key, isOwnerActive: () => boolean) => KeyedLatestRequestTicket;
  invalidate: (key: Key) => void;
  invalidateAll: () => void;
}

const inactiveTicket: KeyedLatestRequestTicket = {
  isCurrent: () => false,
};

export const createKeyedLatestRequestFence = <Key>(): KeyedLatestRequestFence<Key> => {
  let ownerGeneration = 0;
  const keyGenerations = new Map<Key, number>();

  const invalidate = (key: Key) => {
    keyGenerations.set(key, (keyGenerations.get(key) ?? 0) + 1);
  };

  const invalidateAll = () => {
    ownerGeneration += 1;
    keyGenerations.clear();
  };

  const begin = (
    key: Key,
    isOwnerActive: () => boolean,
  ): KeyedLatestRequestTicket => {
    if (!isOwnerActive()) {
      return inactiveTicket;
    }

    const requestOwnerGeneration = ownerGeneration;
    const requestKeyGeneration = (keyGenerations.get(key) ?? 0) + 1;
    keyGenerations.set(key, requestKeyGeneration);

    return {
      isCurrent: () => (
        isOwnerActive()
        && ownerGeneration === requestOwnerGeneration
        && keyGenerations.get(key) === requestKeyGeneration
      ),
    };
  };

  return { begin, invalidate, invalidateAll };
};
