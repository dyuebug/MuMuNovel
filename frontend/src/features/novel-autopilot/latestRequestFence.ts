export interface LatestRequestTicket {
  isCurrent: () => boolean;
}

export interface LatestRequestFence {
  begin: (isOwnerActive: () => boolean) => LatestRequestTicket;
  invalidate: () => void;
}

const inactiveTicket: LatestRequestTicket = {
  isCurrent: () => false,
};

export const createLatestRequestFence = (): LatestRequestFence => {
  let generation = 0;

  const invalidate = () => {
    generation += 1;
  };

  const begin = (isOwnerActive: () => boolean): LatestRequestTicket => {
    if (!isOwnerActive()) {
      return inactiveTicket;
    }
    const requestGeneration = ++generation;
    return {
      isCurrent: () => (
        generation === requestGeneration
        && isOwnerActive()
      ),
    };
  };

  return { begin, invalidate };
};
