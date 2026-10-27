import { trackedBackgroundTaskApi } from '../../background-tasks/trackedClient';
import { createBackgroundTaskPollingRunner } from '../../../services/modules/wizardBackgroundPolling';
import { createWizardStreamApi } from '../../../services/modules/wizardStreams';

export const trackedWizardStreamApi = createWizardStreamApi(
  createBackgroundTaskPollingRunner(trackedBackgroundTaskApi),
);
