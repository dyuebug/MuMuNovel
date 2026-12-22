import { message } from 'antd';

import { trackedChapterBatchTaskApi as chapterBatchTaskApi } from './trackedClient';
import {
  createBatchGenerationRestoreRuntime,
  type BatchGenerationRestoreOptions,
} from './restoreRuntime';

const restoreRuntime = createBatchGenerationRestoreRuntime({
  getActiveBatchGenerateTask: (projectId, isCurrent) => (
    chapterBatchTaskApi.getActiveBatchGenerateTask(projectId, isCurrent)
  ),
  reportError: (error) => console.error('Failed to restore batch task.', error),
  showRestoredMessage: () => message.info('Restored the active batch generation task.'),
});

export const restoreActiveBatchGenerationTask = (
  options: BatchGenerationRestoreOptions,
): Promise<void> => restoreRuntime.restoreActiveTask(options);
