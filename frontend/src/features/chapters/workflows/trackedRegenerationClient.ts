import { createChapterPartialRegenerationApi } from '../../../services/modules/chapterPartialRegeneration';
import { trackedBackgroundTaskApi } from '../../background-tasks/trackedClient';

export const trackedChapterPartialRegenerationApi = createChapterPartialRegenerationApi(
  trackedBackgroundTaskApi,
);
