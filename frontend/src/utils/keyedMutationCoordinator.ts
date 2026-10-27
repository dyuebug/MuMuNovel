export interface KeyedMutationCoordinator<Key> {
  run: <Result>(key: Key, operation: () => Promise<Result>) => Promise<Result>;
  runExclusive: <Result>(operation: () => Promise<Result>) => Promise<Result>;
}

const settled = (promise: Promise<unknown>): Promise<void> => (
  promise.then(() => undefined, () => undefined)
);

export const createKeyedMutationCoordinator = <Key>(): KeyedMutationCoordinator<Key> => {
  let exclusiveTail = Promise.resolve();
  const keyedTails = new Map<Key, Promise<void>>();

  const run = <Result>(key: Key, operation: () => Promise<Result>): Promise<Result> => {
    const predecessor = Promise.all([
      exclusiveTail,
      keyedTails.get(key) ?? Promise.resolve(),
    ]);
    const result = predecessor.then(operation);
    const tail = settled(result);
    keyedTails.set(key, tail);
    void tail.then(() => {
      if (keyedTails.get(key) === tail) {
        keyedTails.delete(key);
      }
    });
    return result;
  };

  const runExclusive = <Result>(operation: () => Promise<Result>): Promise<Result> => {
    const predecessor = Promise.all([
      exclusiveTail,
      ...keyedTails.values(),
    ]);
    const result = predecessor.then(operation);
    exclusiveTail = settled(result);
    return result;
  };

  return { run, runExclusive };
};
