import { useCallback, useEffect, useRef, type MutableRefObject } from 'react';

import { useBackgroundTaskStore } from '../../../store/backgroundTasks';
import type { Chapter } from '../../../types';
import {
  claimBackgroundTaskPolling,
  releaseBackgroundTaskPolling,
} from '../../background-tasks/commands';
import { startBatchGenerationPolling, type BatchGenerationPollingSession } from '../batch-generation/polling';
import type { ChapterBatchBrowserNotifier } from '../batch-generation/browserNotification';
import { restoreActiveBatchGenerationTask } from '../batch-generation/restore';
import {
  getPersistedChapterBatchTaskMeta,
  persistChapterBatchTaskMeta,
  removePersistedChapterBatchTaskMeta,
} from '../batch-generation/taskMetaStorage';
import type {
  BatchProgressState,
  BatchTaskMeta,
} from '../batch-generation/types';

interface UseChapterBatchGenerationSessionOptions {
  currentProjectId?: string | null;
  currentProjectTitle?: string;
  currentProjectIdRef: MutableRefObject<string | null>;
  isPageActiveRef: MutableRefObject<boolean>;
  loadAnalysisTasks: (chaptersToLoad?: Chapter[]) => Promise<void>;
  refreshChapters: () => Promise<Chapter[]>;
  refreshAfterCancellation: () => void;
  reloadCurrentProject: () => Promise<void>;
  setBatchGenerateVisible: (value: boolean) => void;
  setBatchGenerating: (value: boolean) => void;
  setBatchProgress: (progress: BatchProgressState | null) => void;
  setBatchTaskId: (taskId: string | null) => void;
  showBrowserNotification: ChapterBatchBrowserNotifier;
  triggerDeferredBatchAnalysis: (
    startChapterNumber: number,
    count: number,
    latestChapters: Chapter[],
  ) => Promise<void> | void;
}

let nextBatchPollingOwnerId = 0;

export function useChapterBatchGenerationSession({
  currentProjectId,
  currentProjectTitle,
  currentProjectIdRef,
  isPageActiveRef,
  loadAnalysisTasks,
  refreshChapters,
  refreshAfterCancellation,
  reloadCurrentProject,
  setBatchGenerateVisible,
  setBatchGenerating,
  setBatchProgress,
  setBatchTaskId,
  showBrowserNotification,
  triggerDeferredBatchAnalysis,
}: UseChapterBatchGenerationSessionOptions) {
  const activeTaskIdRef = useRef<string | null>(null);
  const pollingSessionRef = useRef<BatchGenerationPollingSession | null>(null);
  const pollingOwnerIdRef = useRef<string | null>(null);
  const restoreAttemptRef = useRef(0);
  const taskMetaRef = useRef<Record<string, BatchTaskMeta>>({});

  if (pollingOwnerIdRef.current === null) {
    nextBatchPollingOwnerId += 1;
    pollingOwnerIdRef.current = `chapter-batch-session:${nextBatchPollingOwnerId}`;
  }

  const stopBatchPollingSession = useCallback(() => {
    const activeTaskId = activeTaskIdRef.current;
    pollingSessionRef.current?.stop();
    pollingSessionRef.current = null;
    activeTaskIdRef.current = null;
    if (activeTaskId && pollingOwnerIdRef.current) {
      releaseBackgroundTaskPolling(activeTaskId, pollingOwnerIdRef.current);
    }
  }, []);

  const rememberBatchTaskMeta = useCallback((taskId: string, taskMeta: BatchTaskMeta) => {
    taskMetaRef.current[taskId] = taskMeta;
  }, []);

  const registerBatchTaskMeta = useCallback((taskId: string, taskMeta: BatchTaskMeta) => {
    rememberBatchTaskMeta(taskId, taskMeta);
    persistChapterBatchTaskMeta(taskId, taskMeta);
  }, [rememberBatchTaskMeta]);

  const removeBatchTaskMeta = useCallback((taskId: string) => {
    delete taskMetaRef.current[taskId];
    removePersistedChapterBatchTaskMeta(taskId);
  }, []);

  const isCurrentProject = useCallback(() => (
    Boolean(currentProjectId) && isPageActiveRef.current && currentProjectIdRef.current === currentProjectId
  ), [currentProjectId, currentProjectIdRef, isPageActiveRef]);

  const beginBatchRequest = useCallback(() => {
    const request = ++restoreAttemptRef.current;
    return () => isCurrentProject() && restoreAttemptRef.current === request;
  }, [isCurrentProject]);

  const startBatchPolling = useCallback((taskId: string) => {
    if (!currentProjectId || !isCurrentProject()) {
      return;
    }
    const projectId = currentProjectId;
    const pollingOwnerId = pollingOwnerIdRef.current;
    if (!pollingOwnerId) {
      return;
    }

    restoreAttemptRef.current += 1;
    stopBatchPollingSession();
    activeTaskIdRef.current = taskId;
    claimBackgroundTaskPolling(taskId, pollingOwnerId);
    setBatchTaskId(taskId);

    const session = startBatchGenerationPolling({
      taskId,
      projectId,
      projectTitle: currentProjectTitle,
      refreshChapters,
      loadAnalysisTasks,
      reloadCurrentProject,
      setBatchProgress,
      setBatchGenerating,
      resolveTaskMeta: (targetTaskId, targetProjectId) => (
        taskMetaRef.current[targetTaskId]
        ?? getPersistedChapterBatchTaskMeta(targetTaskId, targetProjectId)
      ),
      removeTaskMeta: removeBatchTaskMeta,
      triggerDeferredBatchAnalysis,
      showBrowserNotification,
      closeBatchUi: () => {
        if (activeTaskIdRef.current !== taskId) {
          return;
        }
        stopBatchPollingSession();
        setBatchGenerateVisible(false);
        setBatchTaskId(null);
        setBatchProgress(null);
      },
      isPollingSessionActive: () => (
        isPageActiveRef.current
        && currentProjectIdRef.current === projectId
        && activeTaskIdRef.current === taskId
      ),
    });
    pollingSessionRef.current = session;
  }, [
    currentProjectId,
    currentProjectIdRef,
    currentProjectTitle,
    isCurrentProject,
    isPageActiveRef,
    loadAnalysisTasks,
    refreshChapters,
    reloadCurrentProject,
    removeBatchTaskMeta,
    setBatchGenerateVisible,
    setBatchGenerating,
    setBatchProgress,
    setBatchTaskId,
    showBrowserNotification,
    stopBatchPollingSession,
    triggerDeferredBatchAnalysis,
  ]);

  const restoreBatchTask = useCallback(async () => {
    if (!currentProjectId) {
      return;
    }
    const projectId = currentProjectId;
    const isRestoreSessionActive = beginBatchRequest();

    await restoreActiveBatchGenerationTask({
      projectId,
      getPersistedTaskMeta: getPersistedChapterBatchTaskMeta,
      rememberTaskMeta: rememberBatchTaskMeta,
      setBatchTaskId,
      setBatchProgress,
      setBatchGenerating,
      setBatchGenerateVisible,
      startBatchPolling,
      isRestoreSessionActive,
    });
  }, [
    beginBatchRequest,
    currentProjectId,
    rememberBatchTaskMeta,
    setBatchGenerateVisible,
    setBatchGenerating,
    setBatchProgress,
    setBatchTaskId,
    startBatchPolling,
  ]);

  // 页面和任务中心共用取消结果，同步停止在途轮询后再刷新已生成的章节。
  useEffect(() => useBackgroundTaskStore.subscribe(({ tasks }) => {
    const taskId = activeTaskIdRef.current;
    if (!taskId || !isCurrentProject() || tasks[taskId]?.status !== 'cancelled') return;
    stopBatchPollingSession();
    removeBatchTaskMeta(taskId);
    setBatchGenerating(false);
    setBatchGenerateVisible(false);
    setBatchTaskId(null);
    setBatchProgress(null);
    refreshAfterCancellation();
  }), [
    isCurrentProject, refreshAfterCancellation, removeBatchTaskMeta, setBatchGenerateVisible,
    setBatchGenerating, setBatchProgress, setBatchTaskId, stopBatchPollingSession,
  ]);

  useEffect(() => {
    stopBatchPollingSession();
    setBatchGenerating(false);
    setBatchGenerateVisible(false);
    setBatchTaskId(null);
    setBatchProgress(null);

    return () => {
      restoreAttemptRef.current += 1;
      stopBatchPollingSession();
    };
  }, [
    currentProjectId,
    setBatchGenerateVisible,
    setBatchGenerating,
    setBatchProgress,
    setBatchTaskId,
    stopBatchPollingSession,
  ]);

  return {
    beginBatchRequest,
    isCurrentProject,
    registerBatchTaskMeta,
    restoreBatchTask,
    startBatchPolling,
  };
}
