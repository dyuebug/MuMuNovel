import { useCallback } from 'react';
import { runStoreMutation } from './storeMutationHelpers';

export interface EntityCrudSyncConfig<TItem, TCreateInput, TUpdateInput> {
  refresh: (projectId?: string) => Promise<TItem[]>;
  create: (data: TCreateInput) => Promise<TItem>;
  update: (id: string, data: TUpdateInput) => Promise<TItem>;
  remove: (id: string) => Promise<unknown>;
  addToStore: (item: TItem) => void;
  updateInStore: (id: string, item: TItem) => void;
  removeFromStore: (id: string) => void;
  getItemById?: (id: string) => TItem | undefined;
  afterSuccessfulMutation?: (result: TItem) => void;
  afterSuccessfulDelete?: (item: TItem | undefined, id: string) => void;
  shouldApplyMutationResult?: (result: TItem) => boolean;
  createErrorLabel: string;
  updateErrorLabel: string;
  deleteErrorLabel: string;
}

export function useEntityCrudSync<TItem, TCreateInput, TUpdateInput>({
  refresh,
  create,
  update,
  remove,
  addToStore,
  updateInStore,
  removeFromStore,
  getItemById,
  afterSuccessfulMutation,
  afterSuccessfulDelete,
  shouldApplyMutationResult,
  createErrorLabel,
  updateErrorLabel,
  deleteErrorLabel,
}: EntityCrudSyncConfig<TItem, TCreateInput, TUpdateInput>) {
  const refreshItems = useCallback(async (projectId?: string) => {
    return refresh(projectId);
  }, [refresh]);

  const createItem = useCallback(async (data: TCreateInput) => {
    return runStoreMutation({
      request: () => create(data),
      onSuccess: (created) => {
        afterSuccessfulMutation?.(created);
        if (!shouldApplyMutationResult || shouldApplyMutationResult(created)) {
          addToStore(created);
        }
      },
      errorLogLabel: createErrorLabel,
    });
  }, [create, addToStore, afterSuccessfulMutation, shouldApplyMutationResult, createErrorLabel]);

  const updateItem = useCallback(async (id: string, data: TUpdateInput) => {
    return runStoreMutation({
      request: () => update(id, data),
      onSuccess: (updated) => {
        afterSuccessfulMutation?.(updated);
        if (!shouldApplyMutationResult || shouldApplyMutationResult(updated)) {
          updateInStore(id, updated);
        }
      },
      errorLogLabel: updateErrorLabel,
    });
  }, [update, updateInStore, afterSuccessfulMutation, shouldApplyMutationResult, updateErrorLabel]);

  const deleteItem = useCallback(async (id: string) => {
    return runStoreMutation({
      request: async () => {
        const existingItem = getItemById?.(id);
        await remove(id);
        return { id, item: existingItem };
      },
      onSuccess: ({ id: deletedId, item }) => {
        afterSuccessfulDelete?.(item, deletedId);
        if (!shouldApplyMutationResult || (item !== undefined && shouldApplyMutationResult(item))) {
          removeFromStore(deletedId);
        }
      },
      errorLogLabel: deleteErrorLabel,
    });
  }, [remove, removeFromStore, getItemById, afterSuccessfulDelete, shouldApplyMutationResult, deleteErrorLabel]);

  return {
    refreshItems,
    createItem,
    updateItem,
    deleteItem,
  };
}
