import { syncChapterAnalysisTaskToStore } from '../background-tasks/storeSync';
import { createPendingChapterAnalysisTaskTracker } from './analysisTaskTrackingFactory';

export const trackPendingChapterAnalysisTask = createPendingChapterAnalysisTaskTracker(
  syncChapterAnalysisTaskToStore,
);
