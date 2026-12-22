import { useEntityCrudSync } from '../../store/entityCrudSyncHooks';
import type { Chapter, ChapterCreate, ChapterUpdate } from '../../types';
import { silentRequestConfig } from '../../services/core/httpClient';
import { chapterApi } from '../../services/modules/chapters';
import { useStore } from '../../store';
import { loadProjectChapters } from './queries';
import { invalidateProjectCollectionFreshness } from '../projects/collectionRefresh';

const saveChapter = (id: string, data: ChapterUpdate) => chapterApi.updateChapter(id, data, silentRequestConfig());
const findChapter = (id: string) => useStore.getState().chapters.find((chapter) => chapter.id === id);
const isCurrentProject = (chapter: Chapter) => useStore.getState().currentProject?.id === chapter.project_id;
const invalidateChapters = (chapter?: Chapter) => {
  invalidateProjectCollectionFreshness('chapters', chapter?.project_id);
};

export function useChapterCommands() {
  const addChapter = useStore((state) => state.addChapter);
  const updateChapter = useStore((state) => state.updateChapter);
  const removeChapter = useStore((state) => state.removeChapter);

  const {
    createItem: createChapter,
    updateItem: updateChapterSync,
    deleteItem: deleteChapter,
  } = useEntityCrudSync<Chapter, ChapterCreate, ChapterUpdate>({
    refresh: loadProjectChapters,
    create: chapterApi.createChapter,
    update: saveChapter,
    remove: chapterApi.deleteChapter,
    addToStore: addChapter,
    updateInStore: updateChapter,
    removeFromStore: removeChapter,
    getItemById: findChapter,
    afterSuccessfulMutation: invalidateChapters,
    shouldApplyMutationResult: isCurrentProject,
    afterSuccessfulDelete: invalidateChapters,
    createErrorLabel: 'Failed to create chapter:',
    updateErrorLabel: 'Failed to update chapter:',
    deleteErrorLabel: 'Failed to delete chapter:',
  });

  return {
    createChapter,
    updateChapter: updateChapterSync,
    deleteChapter,
  };
}
