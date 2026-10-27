import type { TrackedBackgroundTask } from '../../../store/backgroundTaskModel';

export const getTrackedChapterCancellationMessage = (
  task: TrackedBackgroundTask | null | undefined,
): string | null => {
  if (task?.taskType !== 'chapter_single_generate' || task.status !== 'cancelled') {
    return null;
  }
  return task.error || task.message || 'Generation task was cancelled.';
};
