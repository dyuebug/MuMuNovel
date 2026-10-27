import { useBackgroundTaskStore } from '../../store/backgroundTasks';
import { getTrackedChapterCancellationMessage } from './model/cancellation';

export const getTrackedChapterTaskCancellationMessage = (taskId: string): string | null => (
  getTrackedChapterCancellationMessage(useBackgroundTaskStore.getState().tasks[taskId])
);
