import { useCallback, useEffect, useRef, type MutableRefObject } from 'react';
import { message } from 'antd';

import { chapterApi } from '../../../services/modules/chapters';
import {
  areAnalysisTaskMapsEqual,
  areAnalysisTaskSnapshotsEqual,
  useChapterAnalysisUiStore,
} from '../../../store/chapterAnalysisUi';
import type { AnalysisTask, Chapter } from '../../../types';
import {
  createChapterAnalysisTaskRequestFence,
  type ChapterAnalysisTaskRequestFence,
} from '../analysisTaskRequestFence';
import {
  mergeAnalysisTaskStatusSnapshot,
  pruneAnalysisTasksForChapterSnapshot,
} from '../analysisTaskSnapshot';
import { hasChapterContent } from '../chapterContent';
import { startSerialPolling } from '../../../utils/serialPolling';

type AnalysisTaskMap = Record<string, AnalysisTask>;
type AnalysisTaskMapUpdater = AnalysisTaskMap | ((previous: AnalysisTaskMap) => AnalysisTaskMap);

const ANALYSIS_POLL_INTERVAL_MS = 2000;
const chapterAnalysisTasksCache = new Map<string, AnalysisTaskMap>();

const isAnalysisTaskInProgress = (task?: AnalysisTask | null): boolean => (
  task?.status === 'pending' || task?.status === 'running'
);

interface UseChapterAnalysisTaskCoordinatorOptions {
  chapters: Chapter[];
  currentProjectId?: string | null;
  currentProjectIdRef: MutableRefObject<string | null>;
  isPageActiveRef: MutableRefObject<boolean>;
}

export interface ChapterAnalysisTaskCoordinator {
  activateAnalysisProject: (projectId: string | null) => void;
  getAnalysisTasksSnapshot: () => AnalysisTaskMap;
  loadAnalysisTasks: (chaptersToLoad?: Chapter[]) => Promise<void>;
  refreshChapterAnalysisTask: (chapterId: string) => Promise<void>;
  startPollingTask: (chapterId: string) => void;
  stopAnalysisPolling: (clearTrackedChapterIds?: boolean) => void;
  updateAnalysisTasksMap: (updater: AnalysisTaskMapUpdater) => void;
}

export function useChapterAnalysisTaskCoordinator({
  chapters,
  currentProjectId,
  currentProjectIdRef,
  isPageActiveRef,
}: UseChapterAnalysisTaskCoordinatorOptions): ChapterAnalysisTaskCoordinator {
  const analysisTasksMapRef = useRef<AnalysisTaskMap>({});
  const analysisRequestFenceRef = useRef<ChapterAnalysisTaskRequestFence>(
    createChapterAnalysisTaskRequestFence(),
  );
  const pollingChapterIdsRef = useRef<Set<string>>(new Set());
  const stopAnalysisPollingRuntimeRef = useRef<(() => void) | null>(null);
  const pollingProjectIdRef = useRef<string | null>(null);

  const commitAnalysisTasksMap = useCallback((
    updater: AnalysisTaskMapUpdater,
    invalidateInFlightRequests: boolean,
  ) => {
    useChapterAnalysisUiStore.getState().setTasksMap((previous) => {
      const candidate = typeof updater === 'function' ? updater(previous) : updater;
      const next = areAnalysisTaskMapsEqual(previous, candidate) ? previous : candidate;

      if (invalidateInFlightRequests && next !== previous) {
        const changedChapterIds = new Set([
          ...Object.keys(previous),
          ...Object.keys(next),
        ]);
        analysisRequestFenceRef.current.begin(
          currentProjectIdRef.current ?? '',
          Array.from(changedChapterIds).filter((chapterId) => (
            !areAnalysisTaskSnapshotsEqual(previous[chapterId], next[chapterId])
          )),
        );
      }

      analysisTasksMapRef.current = next;
      const projectId = currentProjectIdRef.current;
      if (projectId) {
        chapterAnalysisTasksCache.set(projectId, next);
      }

      return next;
    });
  }, [currentProjectIdRef]);

  const updateAnalysisTasksMap = useCallback((updater: AnalysisTaskMapUpdater) => {
    commitAnalysisTasksMap(updater, true);
  }, [commitAnalysisTasksMap]);

  const stopAnalysisPolling = useCallback((clearTrackedChapterIds = true) => {
    stopAnalysisPollingRuntimeRef.current?.();
    stopAnalysisPollingRuntimeRef.current = null;
    pollingProjectIdRef.current = null;

    if (clearTrackedChapterIds) {
      pollingChapterIdsRef.current.clear();
    }
  }, []);

  const syncAnalysisTasksFromBatch = useCallback((
    items: AnalysisTaskMap,
    options?: {
      queriedChapterIds?: readonly string[];
      reset?: boolean;
      notifyOnTerminalTransitions?: boolean;
    },
  ): AnalysisTaskMap => {
    const previousTasks = options?.reset ? {} : analysisTasksMapRef.current;
    const queriedChapterIds = options?.queriedChapterIds ?? Object.keys(items);
    const nextTasks = mergeAnalysisTaskStatusSnapshot(previousTasks, queriedChapterIds, items);

    queriedChapterIds.forEach((chapterId) => {
      const task = items[chapterId];
      if (!task?.has_task || task.status === 'none') {
        return;
      }
      const previousTask = previousTasks[chapterId];
      if (options?.notifyOnTerminalTransitions && previousTask?.status !== task.status) {
        if (task.status === 'completed') {
          message.success('Chapter analysis completed.');
        } else if (task.status === 'failed') {
          message.error(`Chapter analysis failed: ${task.error_message || 'Unknown error'}`);
        }
      }
    });

    if (nextTasks === previousTasks) {
      return previousTasks;
    }

    commitAnalysisTasksMap(nextTasks, false);
    return nextTasks;
  }, [commitAnalysisTasksMap]);

  const pollAnalysisTasksBatch = useCallback(async (
    projectId: string,
    isOwnerActive: () => boolean,
  ) => {
    if (!isOwnerActive()) return;
    const chapterIds = Array.from(pollingChapterIdsRef.current);
    if (!projectId || chapterIds.length === 0) {
      stopAnalysisPolling(false);
      return;
    }

    try {
      const requestTicket = analysisRequestFenceRef.current.begin(projectId, chapterIds);
      const response = await chapterApi.getBatchChapterAnalysisStatus(chapterIds);
      if (
        !isOwnerActive()
        || !isPageActiveRef.current
        || currentProjectIdRef.current !== projectId
      ) {
        return;
      }

      const currentChapterIds = analysisRequestFenceRef.current.filterCurrentChapterIds(
        requestTicket,
        chapterIds,
      );
      syncAnalysisTasksFromBatch(response.items, {
        queriedChapterIds: currentChapterIds,
        notifyOnTerminalTransitions: true,
      });
      const nextPollingChapterIds = new Set(pollingChapterIdsRef.current);
      currentChapterIds.forEach((chapterId) => {
        if (isAnalysisTaskInProgress(response.items[chapterId])) {
          nextPollingChapterIds.add(chapterId);
        } else {
          nextPollingChapterIds.delete(chapterId);
        }
      });
      pollingChapterIdsRef.current = nextPollingChapterIds;

      if (pollingChapterIdsRef.current.size === 0) {
        stopAnalysisPolling(false);
      }
    } catch (error) {
      if (isOwnerActive()) {
        console.error('Failed to poll analysis tasks.', error);
      }
    }
  }, [currentProjectIdRef, isPageActiveRef, stopAnalysisPolling, syncAnalysisTasksFromBatch]);

  const ensureAnalysisPolling = useCallback((projectId: string) => {
    if (!projectId || pollingChapterIdsRef.current.size === 0) {
      stopAnalysisPolling(false);
      return;
    }

    if (
      stopAnalysisPollingRuntimeRef.current
      && pollingProjectIdRef.current === projectId
    ) {
      return;
    }

    stopAnalysisPolling(false);
    pollingProjectIdRef.current = projectId;
    stopAnalysisPollingRuntimeRef.current = startSerialPolling(
      (isOwnerActive) => pollAnalysisTasksBatch(projectId, isOwnerActive),
      { intervalMs: ANALYSIS_POLL_INTERVAL_MS },
    );
  }, [pollAnalysisTasksBatch, stopAnalysisPolling]);

  const applyAnalysisPollingState = useCallback((projectId: string, tasksMap: AnalysisTaskMap) => {
    pollingChapterIdsRef.current = new Set(
      Object.entries(tasksMap)
        .filter(([, task]) => isAnalysisTaskInProgress(task))
        .map(([chapterId]) => chapterId),
    );

    if (pollingChapterIdsRef.current.size > 0) {
      ensureAnalysisPolling(projectId);
      return;
    }

    stopAnalysisPolling(false);
  }, [ensureAnalysisPolling, stopAnalysisPolling]);

  const loadAnalysisTasks = useCallback(async (chaptersToLoad?: Chapter[]) => {
    const targetProjectId = currentProjectId ?? null;
    const targetChapters = chaptersToLoad ?? chapters;

    if (!targetProjectId) {
      stopAnalysisPolling();
      return;
    }
    if (!isPageActiveRef.current) {
      return;
    }

    currentProjectIdRef.current = targetProjectId;
    if (targetChapters.length === 0) {
      updateAnalysisTasksMap({});
      stopAnalysisPolling();
      return;
    }

    if (!chaptersToLoad) {
      const cachedTasks = chapterAnalysisTasksCache.get(targetProjectId);
      if (cachedTasks) {
        updateAnalysisTasksMap(cachedTasks);
        applyAnalysisPollingState(targetProjectId, cachedTasks);
      }
    }

    const prunedTasks = pruneAnalysisTasksForChapterSnapshot(
      analysisTasksMapRef.current,
      targetChapters,
    );
    if (prunedTasks !== analysisTasksMapRef.current) {
      updateAnalysisTasksMap(prunedTasks);
    }

    const targetChapterIds = targetChapters
      .filter(hasChapterContent)
      .map((chapter) => chapter.id);
    if (targetChapterIds.length === 0) {
      updateAnalysisTasksMap(prunedTasks);
      stopAnalysisPolling();
      return;
    }

    try {
      const requestTicket = analysisRequestFenceRef.current.begin(
        targetProjectId,
        targetChapterIds,
      );
      const response = await chapterApi.getBatchChapterAnalysisStatus(
        targetChapterIds,
      );
      if (!isPageActiveRef.current || currentProjectIdRef.current !== targetProjectId) {
        return;
      }

      const currentChapterIds = analysisRequestFenceRef.current.filterCurrentChapterIds(
        requestTicket,
        targetChapterIds,
      );
      const tasksMap = mergeAnalysisTaskStatusSnapshot(
        analysisTasksMapRef.current,
        currentChapterIds,
        response.items,
      );
      if (tasksMap !== analysisTasksMapRef.current) {
        commitAnalysisTasksMap(tasksMap, false);
      }
      applyAnalysisPollingState(targetProjectId, tasksMap);
    } catch (error) {
      console.error('Failed to load chapter analysis tasks.', error);
    }
  }, [
    applyAnalysisPollingState,
    chapters,
    commitAnalysisTasksMap,
    currentProjectId,
    currentProjectIdRef,
    isPageActiveRef,
    stopAnalysisPolling,
    updateAnalysisTasksMap,
  ]);

  const startPollingTask = useCallback((chapterId: string) => {
    pollingChapterIdsRef.current.add(chapterId);
    const projectId = currentProjectIdRef.current ?? currentProjectId ?? null;
    if (projectId) {
      ensureAnalysisPolling(projectId);
    }
  }, [currentProjectId, currentProjectIdRef, ensureAnalysisPolling]);

  const refreshChapterAnalysisTask = useCallback(async (chapterId: string) => {
    const projectId = currentProjectIdRef.current ?? currentProjectId ?? null;
    if (!projectId || !isPageActiveRef.current) {
      return;
    }

    const requestTicket = analysisRequestFenceRef.current.begin(projectId, [chapterId]);
    const task = await chapterApi.getChapterAnalysisStatus(chapterId);
    if (!isPageActiveRef.current || currentProjectIdRef.current !== projectId) {
      return;
    }

    const [currentChapterId] = analysisRequestFenceRef.current.filterCurrentChapterIds(
      requestTicket,
      [chapterId],
    );
    if (!currentChapterId) {
      return;
    }

    syncAnalysisTasksFromBatch({ [chapterId]: task }, {
      queriedChapterIds: [chapterId],
      notifyOnTerminalTransitions: true,
    });
    if (isAnalysisTaskInProgress(task)) {
      startPollingTask(chapterId);
      return;
    }

    pollingChapterIdsRef.current.delete(chapterId);
    if (pollingChapterIdsRef.current.size === 0) {
      stopAnalysisPolling(false);
    }
  }, [
    currentProjectId,
    currentProjectIdRef,
    isPageActiveRef,
    startPollingTask,
    stopAnalysisPolling,
    syncAnalysisTasksFromBatch,
  ]);

  const activateAnalysisProject = useCallback((projectId: string | null) => {
    analysisRequestFenceRef.current.reset(projectId);
    currentProjectIdRef.current = projectId;
    stopAnalysisPolling();
    updateAnalysisTasksMap(projectId ? (chapterAnalysisTasksCache.get(projectId) ?? {}) : {});
  }, [currentProjectIdRef, stopAnalysisPolling, updateAnalysisTasksMap]);

  const getAnalysisTasksSnapshot = useCallback(() => analysisTasksMapRef.current, []);

  useEffect(() => () => {
    stopAnalysisPolling();
  }, [stopAnalysisPolling]);

  return {
    activateAnalysisProject,
    getAnalysisTasksSnapshot,
    loadAnalysisTasks,
    refreshChapterAnalysisTask,
    startPollingTask,
    stopAnalysisPolling,
    updateAnalysisTasksMap,
  };
}
