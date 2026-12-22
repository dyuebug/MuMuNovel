import { isSameTaskRun, type TrackedBackgroundTask } from '../../store/backgroundTaskModel';

export type TrackedResponseGuard = () => boolean;

export const captureTaskReadGuard = (getTasks: () => Record<string, TrackedBackgroundTask>) => {
  const before = getTasks();
  return (taskId: string) => isSameTaskRun(before[taskId], getTasks()[taskId]);
};

export class StaleChapterTaskReadError extends Error {
  constructor() {
    super('Chapter task changed while reading its status.');
  }
}

export const shouldTrackResponse = (guard?: TrackedResponseGuard): boolean => (
  guard?.() ?? true
);
