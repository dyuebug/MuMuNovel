import type { TrackedBackgroundTask } from '../../store/backgroundTasks';
import { createCompletedTaskRefreshRegistration } from '../background-tasks/completedTaskRefresh';
import { isNovelAutopilotDataTaskType } from './backgroundTaskSync';

const AUTOPILOT_PROJECT_DATA_REFRESH_KEY_PREFIX = 'background-task-refresh:autopilot-project-data:';

const autopilotProjectDataRefreshRegistration = createCompletedTaskRefreshRegistration<TrackedBackgroundTask>(
  AUTOPILOT_PROJECT_DATA_REFRESH_KEY_PREFIX,
  (task) => isNovelAutopilotDataTaskType(task.taskType),
);

export const autopilotProjectDataRefreshMarker = autopilotProjectDataRefreshRegistration.marker;
export const selectCompletedNovelAutopilotDataTaskRefreshSignature = autopilotProjectDataRefreshRegistration.selectSignature;
