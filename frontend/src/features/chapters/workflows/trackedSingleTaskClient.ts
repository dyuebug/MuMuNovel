import { chapterSingleTaskApi } from '../../../services/modules/chapterSingleTasks';
import {
  syncBackgroundTaskUpdateToStore,
  syncChapterTaskToStore,
} from '../../background-tasks/storeSync';
import { createTrackedChapterSingleTaskApi } from './trackedSingleTaskClientFactory';

export const trackedChapterSingleTaskApi = createTrackedChapterSingleTaskApi(
  chapterSingleTaskApi,
  {
    syncChapterTask: syncChapterTaskToStore,
    syncTaskUpdate: syncBackgroundTaskUpdateToStore,
  },
);
