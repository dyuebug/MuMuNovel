export type BackgroundTaskPollingOwners = Record<string, string>;

export const claimBackgroundTaskPollingOwner = (
  owners: BackgroundTaskPollingOwners,
  taskId: string,
  ownerId: string,
): BackgroundTaskPollingOwners => {
  if (!taskId || !ownerId || owners[taskId] === ownerId) {
    return owners;
  }
  return { ...owners, [taskId]: ownerId };
};

export const releaseBackgroundTaskPollingOwner = (
  owners: BackgroundTaskPollingOwners,
  taskId: string,
  ownerId: string,
): BackgroundTaskPollingOwners => {
  if (owners[taskId] !== ownerId) {
    return owners;
  }
  const nextOwners = { ...owners };
  delete nextOwners[taskId];
  return nextOwners;
};
