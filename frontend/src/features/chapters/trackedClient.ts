import { chapterApi } from '../../services/modules/chapters';
import {
  syncBackgroundTaskUpdateToStore,
  syncChapterAnalysisTaskToStore,
} from '../background-tasks/storeSync';
import { createTrackedChapterApi } from './trackedClientFactory';

export const trackedChapterApi = createTrackedChapterApi(
  chapterApi,
  {
    syncAnalysisTask: syncChapterAnalysisTaskToStore,
    syncTaskUpdate: syncBackgroundTaskUpdateToStore,
  },
);
