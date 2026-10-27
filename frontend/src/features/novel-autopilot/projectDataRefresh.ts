import { loadProjectChapters } from '../chapters/queries';
import { loadProjectCharacters } from '../characters/queries';
import { loadProjectOutlines } from '../outlines/queries';
import { invalidateProjectCareers, loadProjectCareers } from '../../services/projectCareers';
import {
  invalidateProjectCollectionFreshness,
} from '../projects/collectionRefresh';
import { syncProjectToStoreById } from '../projects/storeSync';
import {
  createAutopilotProjectDataRefreshFlightCoordinator,
  refreshAutopilotProjectDataSources,
} from './projectDataRefreshCoordinator';
import type { AutopilotProjectDataRevision } from './projectDataRevision';

const performProjectDataRefresh = async (
  projectId: string,
  revision: AutopilotProjectDataRevision,
) => {
  if (revision.sources.includes('careers')) {
    invalidateProjectCareers(projectId);
  }
  if (revision.sources.includes('characters')) {
    invalidateProjectCollectionFreshness('characters', projectId);
  }
  if (revision.sources.includes('outlines')) {
    invalidateProjectCollectionFreshness('outlines', projectId);
  }
  if (revision.sources.includes('chapters')) {
    invalidateProjectCollectionFreshness('chapters', projectId);
  }

  await refreshAutopilotProjectDataSources({
    refreshProject: () => syncProjectToStoreById(
      projectId,
      { preserveDifferentCurrentProject: true },
    ),
    refreshCareers: () => loadProjectCareers(projectId),
    refreshCharacters: () => loadProjectCharacters(
      projectId,
      { force: true, silent: true, throwOnError: true },
    ),
    refreshOutlines: () => loadProjectOutlines(
      projectId,
      { force: true, silent: true, throwOnError: true },
    ),
    refreshChapters: () => loadProjectChapters(
      projectId,
      { force: true, silent: true, throwOnError: true },
    ),
  }, revision.sources);
};

const projectDataRefreshFlights = createAutopilotProjectDataRefreshFlightCoordinator(
  performProjectDataRefresh,
);

export const createAutopilotProjectDataRefreshOwner = () => (
  projectDataRefreshFlights.createOwner()
);
