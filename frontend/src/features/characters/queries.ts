import { useCallback } from 'react';
import { characterApi } from '../../services/modules/characters';
import { useStore } from '../../store';
import {
  loadProjectCollection,
  type ProjectCollectionRefreshMap,
  type RefreshCollectionOptions,
} from '../projects/collectionRefresh';
import type { Character } from '../../types';

const characterRefreshPromises: ProjectCollectionRefreshMap<Character> = new Map();

export async function loadProjectCharacters(projectId?: string, options: RefreshCollectionOptions = {}) {
  return loadProjectCollection<Character>({
    projectId,
    options,
    refreshPromises: characterRefreshPromises,
    collection: 'characters',
    request: (id) => characterApi.getCharacters(id),
    updateStore: (characters) => useStore.getState().setCharacters(characters),
    errorLogLabel: 'Failed to load characters:',
    errorMessage: 'Failed to load characters',
  });
}

export function useCharacterQueries() {
  const refreshCharacters = useCallback(async (
    projectId?: string,
    options: RefreshCollectionOptions = {},
  ) => {
    return loadProjectCharacters(projectId, options);
  }, []);

  return {
    refreshCharacters,
  };
}
