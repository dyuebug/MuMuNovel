import { useEffect, useLayoutEffect, useRef } from 'react';

import {
  createCompletedTaskRefreshLock,
  runCompletedTaskRefresh,
  type CompletedTaskRefreshMarker,
} from '../completedTaskRefresh';
import { useCompletedTaskRefreshRetry } from './useCompletedTaskRefreshRetry';

export interface CompletedTaskRefreshInvocation {
  taskId: string;
  signatureParts: string[];
}

interface UseCompletedTaskRefreshOptions {
  enabled?: boolean;
  marker: CompletedTaskRefreshMarker;
  onError: (error: unknown) => void;
  refresh: (invocation: CompletedTaskRefreshInvocation) => Promise<unknown>;
  retryDelayMs: number;
  signature: string;
}

export const useCompletedTaskRefresh = ({
  enabled = true,
  marker,
  onError,
  refresh,
  retryDelayMs,
  signature,
}: UseCompletedTaskRefreshOptions) => {
  const lockRef = useRef(createCompletedTaskRefreshLock());
  const mountedRef = useRef(true);
  const currentStateRef = useRef({ enabled, signature });
  const handlersRef = useRef({ onError, refresh });
  const { retryTick, scheduleRetry } = useCompletedTaskRefreshRetry(retryDelayMs);

  useLayoutEffect(() => {
    currentStateRef.current = { enabled, signature };
    handlersRef.current = { onError, refresh };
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

    const isCurrentInvocation = () => (
      mountedRef.current
      && currentStateRef.current.enabled
      && currentStateRef.current.signature === signature
    );

    void runCompletedTaskRefresh({
      refresh: () => handlersRef.current.refresh({ taskId, signatureParts }),
      markHandled: () => {
        if (isCurrentInvocation()) {
          marker.markHandled(taskId);
        }
      },
      scheduleRetry: () => {
        if (isCurrentInvocation()) {
          scheduleRetry();
        }
      },
      onError: (error) => {
        if (isCurrentInvocation()) {
          handlersRef.current.onError(error);
        }
      },
    }).finally(() => {
      lockRef.current.release(taskId);
    });
  }, [enabled, marker, retryTick, scheduleRetry, signature]);
};
