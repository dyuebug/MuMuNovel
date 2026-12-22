import { chapterSingleTaskApi } from '../../../services/modules/chapterSingleTasks';
import {
  captureChapterTaskReadGuard,
  syncBackgroundTaskUpdateToStore,
  syncChapterTaskToStore,
} from '../../background-tasks/storeSync';
import { createTrackedChapterSingleTaskApi } from './trackedSingleTaskClientFactory';

export const trackedChapterSingleTaskApi = createTrackedChapterSingleTaskApi(
  chapterSingleTaskApi,
  {
    captureReadGuard: captureChapterTaskReadGuard,
    syncChapterTask: syncChapterTaskToStore,
    syncTaskUpdate: syncBackgroundTaskUpdateToStore,
  },
);
