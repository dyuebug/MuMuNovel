import { chapterBatchTaskApi } from '../../../services/modules/chapterBatchTasks';
import {
  syncBackgroundTaskUpdateToStore,
  syncChapterActiveTaskListToStore,
  syncChapterTaskToStore,
} from '../../background-tasks/storeSync';
import { createTrackedChapterBatchTaskApi } from './trackedClientFactory';

export const trackedChapterBatchTaskApi = createTrackedChapterBatchTaskApi(
  chapterBatchTaskApi,
  {
    syncActiveList: syncChapterActiveTaskListToStore,
    syncChapterTask: syncChapterTaskToStore,
    syncTaskUpdate: syncBackgroundTaskUpdateToStore,
  },
);
