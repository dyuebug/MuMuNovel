import { useEffect, useLayoutEffect, useRef } from 'react';

import {
  createCompletedTaskRefreshLock,
  runCompletedTaskRefresh,
  type CompletedTaskRefreshMarker,
} from '../completedTaskRefresh';
import type { CompletedTaskRefreshInvocation } from './useCompletedTaskRefresh';
import { useCompletedTaskRefreshRetry } from './useCompletedTaskRefreshRetry';

type DeferredRefreshScheduler = (callback: () => void) => () => void;

interface UseDeferredCompletedTaskRefreshOptions<TResult> {
  enabled?: boolean;
  marker: CompletedTaskRefreshMarker;
  onPrimaryError: (error: unknown) => void;
  onSecondaryError: (error: unknown) => void;
  refreshPrimary: (invocation: CompletedTaskRefreshInvocation) => Promise<TResult>;
  refreshSecondary: (
    result: TResult,
    invocation: CompletedTaskRefreshInvocation,
  ) => Promise<unknown>;
  retryDelayMs: number;
  schedule: DeferredRefreshScheduler;
  signature: string;
}

export const useDeferredCompletedTaskRefresh = <TResult,>({
  enabled = true,
  marker,
  onPrimaryError,
  onSecondaryError,
  refreshPrimary,
  refreshSecondary,
  retryDelayMs,
  schedule,
  signature,
}: UseDeferredCompletedTaskRefreshOptions<TResult>) => {
  const lockRef = useRef(createCompletedTaskRefreshLock());
  const mountedRef = useRef(true);
  const currentStateRef = useRef({ enabled, signature });
  const handlersRef = useRef({
    onPrimaryError,
    onSecondaryError,
    refreshPrimary,
    refreshSecondary,
  });
  const { retryTick, scheduleRetry } = useCompletedTaskRefreshRetry(retryDelayMs);

  useLayoutEffect(() => {
    currentStateRef.current = { enabled, signature };
    handlersRef.current = {
      onPrimaryError,
      onSecondaryError,
      refreshPrimary,
      refreshSecondary,
    };
  });

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (!enabled || !signature) {
      return;
    }

    const [taskId, ...signatureParts] = signature.split(':');
    if (!taskId || marker.hasBeenHandled(taskId) || !lockRef.current.acquire(taskId)) {
      return;
    }

    const invocation = { taskId, signatureParts };
    let cancelled = false;
    let released = false;
    let cancelPrimarySchedule: (() => void) | null = null;
    let cancelSecondarySchedule: (() => void) | null = null;

    const isCurrentInvocation = () => (
      !cancelled
      && mountedRef.current
      && currentStateRef.current.enabled
      && currentStateRef.current.signature === signature
    );
    const release = () => {
      if (!released) {
        released = true;
        lockRef.current.release(taskId);
      }
    };
    const retryCurrentInvocation = () => {
      if (isCurrentInvocation()) {
        scheduleRetry();
      }
    };

    cancelPrimarySchedule = schedule(() => {
      cancelPrimarySchedule = null;
      if (!isCurrentInvocation()) {
        release();
        return;
      }

      void Promise.resolve()
        .then(() => handlersRef.current.refreshPrimary(invocation))
        .then((result) => {
          if (!isCurrentInvocation()) {
            release();
            return;
          }

          cancelSecondarySchedule = schedule(() => {
            cancelSecondarySchedule = null;
            if (!isCurrentInvocation()) {
              release();
              return;
            }

            void runCompletedTaskRefresh({
              refresh: () => handlersRef.current.refreshSecondary(result, invocation),
              markHandled: () => {
                if (isCurrentInvocation()) {
                  marker.markHandled(taskId);
                }
              },
              scheduleRetry: retryCurrentInvocation,
              onError: (error) => {
                if (isCurrentInvocation()) {
                  handlersRef.current.onSecondaryError(error);
                }
              },
            }).finally(release);
          });
        })
        .catch((error) => {
          if (isCurrentInvocation()) {
            handlersRef.current.onPrimaryError(error);
            retryCurrentInvocation();
          }
          release();
        });
    });

    return () => {
      cancelled = true;
      cancelPrimarySchedule?.();
      cancelSecondarySchedule?.();
      cancelPrimarySchedule = null;
      cancelSecondarySchedule = null;
      release();
    };
  }, [enabled, marker, retryTick, schedule, scheduleRetry, signature]);
};
