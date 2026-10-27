import { createInspirationApi } from '../../services/modules/inspiration';
import { trackedBackgroundTaskApi } from '../background-tasks/trackedClient';

export const trackedInspirationApi = createInspirationApi(trackedBackgroundTaskApi);
