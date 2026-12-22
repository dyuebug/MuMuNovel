import type { ChapterBatchGenerateStatusResponse } from '../../../services/modules/chapterTaskTypes';
import type { Chapter } from '../../../types';
import {
  startSerialPolling,
  type SerialPollingTimer,
} from '../../../utils/serialPolling';
import { StaleChapterTaskReadError } from '../../background-tasks/trackedResponseGuard';
import { getBatchManualReviewInfo } from '../../background-tasks/model/chapterTaskProjection';
import type { ChapterBatchBrowserNotifier } from './browserNotification';
import { buildBatchProgressState } from './progressProjection';
import type { BatchProgressState, BatchTaskMeta } from './types';

const POLL_INTERVAL_MS = 2000;
const CLOSE_DELAY_MS = 2000;

export interface BatchGenerationPollingSession {
  stop: () => void;
}

export interface BatchGenerationPollingRuntimePort {
  getStatus: (
    taskId: string,
    projectId: string | undefined,
    isCurrent: () => boolean,
  ) => Promise<ChapterBatchGenerateStatusResponse>;
  timer: SerialPollingTimer;
  scheduleNonUrgentRefresh: (callback: () => void) => () => void;
  showMessage: (type: 'success' | 'warning' | 'error', content: string) => void;
  reportError: (context: string, error: unknown) => void;
}

export interface StartBatchGenerationPollingOptions {
  taskId: string;
  projectId?: string;
  projectTitle?: string;
  refreshChapters: () => Promise<Chapter[]>;
  loadAnalysisTasks: (chaptersToLoad?: Chapter[]) => Promise<void>;
  reloadCurrentProject: () => Promise<void>;
  setBatchProgress: (progress: BatchProgressState | null) => void;
  setBatchGenerating: (value: boolean) => void;
  resolveTaskMeta: (taskId: string, projectId?: string) => BatchTaskMeta | undefined;
  removeTaskMeta: (taskId: string) => void;
  triggerDeferredBatchAnalysis: (
    startChapterNumber: number,
    count: number,
    latestChapters: Chapter[],
  ) => Promise<void> | void;
  showBrowserNotification: ChapterBatchBrowserNotifier;
  closeBatchUi: () => void;
  isPollingSessionActive: () => boolean;
}

export const createBatchGenerationPollingRuntime = (
  port: BatchGenerationPollingRuntimePort,
) => {
  let nextSessionGeneration = 0;
  const activeSessionGenerations = new Map<string, number>();

  return ({
    taskId,
    projectId,
    projectTitle,
    refreshChapters,
    loadAnalysisTasks,
    reloadCurrentProject,
    setBatchProgress,
    setBatchGenerating,
    resolveTaskMeta,
    removeTaskMeta,
    triggerDeferredBatchAnalysis,
    showBrowserNotification,
    closeBatchUi,
    isPollingSessionActive,
  }: StartBatchGenerationPollingOptions): BatchGenerationPollingSession => {
    const sessionKey = `${projectId ?? ''}:${taskId}`;
    const sessionGeneration = nextSessionGeneration + 1;
    nextSessionGeneration = sessionGeneration;
    activeSessionGenerations.set(sessionKey, sessionGeneration);
    let stopPollingRuntime: (() => void) | null = null;
    let closeTimeoutId: number | null = null;
    let cancelDeferredRefresh: (() => void) | null = null;
    let lastSyncedCompleted = -1;
    let progressRefreshInFlight = false;
    let stopped = false;
    let terminal = false;

    const stopPolling = () => {
      stopPollingRuntime?.();
      stopPollingRuntime = null;
    };

    const stop = () => {
      if (stopped) return;
      stopped = true;
      stopPolling();
      if (closeTimeoutId !== null) {
        port.timer.clearTimeout(closeTimeoutId);
        closeTimeoutId = null;
      }
      cancelDeferredRefresh?.();
      cancelDeferredRefresh = null;
      if (activeSessionGenerations.get(sessionKey) === sessionGeneration) {
        activeSessionGenerations.delete(sessionKey);
      }
    };

    const isSessionActive = () => (
      !stopped
      && activeSessionGenerations.get(sessionKey) === sessionGeneration
      && isPollingSessionActive()
    );

    const refreshProgressData = () => {
      if (!isSessionActive()) {
        progressRefreshInFlight = false;
        return;
      }

      void refreshChapters()
        .then((latestChapters) => {
          if (terminal || !isSessionActive()) return;
          return loadAnalysisTasks(latestChapters);
        })
        .then(() => {
          if (terminal || !isSessionActive()) return;
          return reloadCurrentProject();
        })
        .catch((error) => {
          if (isSessionActive()) {
            port.reportError('Failed to refresh chapter data during batch generation polling.', error);
          }
        })
        .finally(() => {
          progressRefreshInFlight = false;
        });
    };

    const finishTerminalTask = async (status: ChapterBatchGenerateStatusResponse) => {
      terminal = true;
      stopPolling();
      cancelDeferredRefresh?.();
      cancelDeferredRefresh = null;
      setBatchGenerating(false);

      const taskMeta = resolveTaskMeta(taskId, projectId);
      let finalChapters: Chapter[] | null = null;
      try {
        finalChapters = await refreshChapters();
        if (!isSessionActive()) return;
        await loadAnalysisTasks(finalChapters);
        if (!isSessionActive()) return;
        await reloadCurrentProject();
      } catch (error) {
        if (!isSessionActive()) return;
        port.reportError('Failed to refresh chapter data after batch generation finished.', error);
      }

      if (!isSessionActive()) return;

      if (status.status === 'completed') {
        port.showMessage('success', `批量生成完成，共生成 ${status.completed} 章。`);
        showBrowserNotification(
          '批量生成已完成',
          `项目“${projectTitle || '未命名项目'}”已完成 ${status.completed} 章生成。`,
          'success',
        );
        if (taskMeta?.autoAnalyze && finalChapters) {
          void triggerDeferredBatchAnalysis(
            taskMeta.startChapterNumber,
            taskMeta.count,
            finalChapters,
          );
        }
      } else if (status.status === 'failed') {
        const manualReviewInfo = getBatchManualReviewInfo(
          status.failed_chapters,
          status.error_message,
          status.terminal_reason,
          status.terminal_label,
          status.review_required,
        );
        if (manualReviewInfo) {
          const reviewMessage = manualReviewInfo.failedMetrics.length > 0
            ? `${manualReviewInfo.message}（关注：${manualReviewInfo.failedMetrics.slice(0, 3).join('、')}）`
            : manualReviewInfo.message;
          port.showMessage('warning', `批量生成需人工复核：${reviewMessage}`);
          showBrowserNotification('批量生成需人工复核', reviewMessage, 'info');
        } else {
          const errorMessage = status.error_message || '未知错误';
          port.showMessage('error', `批量生成失败：${errorMessage}`);
          showBrowserNotification('批量生成失败', errorMessage, 'error');
        }
      } else {
        port.showMessage('warning', '批量生成已取消。');
      }

      removeTaskMeta(taskId);
      closeTimeoutId = port.timer.setTimeout(() => {
        closeTimeoutId = null;
        if (isSessionActive()) closeBatchUi();
      }, CLOSE_DELAY_MS);
    };

    const poll = async (isPollingOwnerActive: () => boolean) => {
      if (!isSessionActive()) {
        stop();
        return;
      }

      const status = await port.getStatus(taskId, projectId, () => isPollingOwnerActive() && isSessionActive());
      if (!isPollingOwnerActive() || !isSessionActive()) {
        if (!isSessionActive()) stop();
        return;
      }

      if (status.batch_id !== taskId) {
        throw new Error('Unexpected batch generation task id.');
      }
      setBatchProgress(buildBatchProgressState(status));
      if (status.status === 'completed' || status.status === 'failed' || status.status === 'cancelled') {
        await finishTerminalTask(status);
        return;
      }
      if (status.completed > 0 && status.completed !== lastSyncedCompleted) {
        lastSyncedCompleted = status.completed;
        if (!progressRefreshInFlight) {
          progressRefreshInFlight = true;
          cancelDeferredRefresh?.();
          cancelDeferredRefresh = port.scheduleNonUrgentRefresh(() => {
            cancelDeferredRefresh = null;
            refreshProgressData();
          });
        }
      }
    };

    const reportPollingError = (error: unknown) => {
      if (isSessionActive() && !(error instanceof StaleChapterTaskReadError)) {
        port.reportError('Failed to poll batch generate task.', error);
      }
    };

    if (!isSessionActive()) {
      stop();
      return { stop };
    }

    stopPollingRuntime = startSerialPolling(poll, {
      intervalMs: POLL_INTERVAL_MS,
      timer: port.timer,
      onError: reportPollingError,
    });
    return { stop };
  };
};
