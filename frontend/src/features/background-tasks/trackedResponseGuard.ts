export type TrackedResponseGuard = () => boolean;

export const shouldTrackResponse = (guard?: TrackedResponseGuard): boolean => (
  guard?.() ?? true
);
