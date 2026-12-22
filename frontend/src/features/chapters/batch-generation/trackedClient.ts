import { chapterBatchTaskApi } from '../../../services/modules/chapterBatchTasks';
import {
  captureChapterTaskReadGuard,
  syncBackgroundTaskUpdateToStore,
  syncChapterActiveTaskListToStore,
  syncChapterTaskToStore,
} from '../../background-tasks/storeSync';
import { createTrackedChapterBatchTaskApi } from './trackedClientFactory';

export const trackedChapterBatchTaskApi = createTrackedChapterBatchTaskApi(
  chapterBatchTaskApi,
  {
    captureReadGuard: captureChapterTaskReadGuard,
    syncActiveList: syncChapterActiveTaskListToStore,
    syncChapterTask: syncChapterTaskToStore,
    syncTaskUpdate: syncBackgroundTaskUpdateToStore,
  },
);
