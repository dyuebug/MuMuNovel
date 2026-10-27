import { useCallback, useMemo } from 'react';

import { novelAutopilotApi } from '../../services/modules/novelAutopilot';
import { syncNovelAutopilotBackgroundTaskSummary } from './backgroundTaskSync';
import type { LatestRequestFence } from './latestRequestFence';
import { createNovelAutopilotMutationCoordinator } from './mutationCoordinator';
import { createNovelAutopilotMutationProjection } from './mutationProjection';
import type { NovelAutopilotWorkbenchAction } from './reducer';
import {
  type LoadedNovelAutopilotRunSnapshot,
  loadNovelAutopilotStepsForRun,
} from './runSnapshot';
import type {
  CreateNovelAutopilotRunRequest,
  CreateNovelAutopilotRunResponse,
  NovelAutopilotHumanDecision,
  NovelAutopilotRun,
  NovelAutopilotRunMutationResponse,
} from './types';

interface CreateNovelAutopilotRunResult {
  response: CreateNovelAutopilotRunResponse;
  snapshot: LoadedNovelAutopilotRunSnapshot;
}

interface UseNovelAutopilotCommandsOptions {
  projectId: string;
  run: NovelAutopilotRun | null;
  requestFence: LatestRequestFence;
  isActive: () => boolean;
  refreshRun: (showRefreshing: boolean) => Promise<void>;
  dispatch: (action: NovelAutopilotWorkbenchAction) => void;
}

export function useNovelAutopilotCommands({
  projectId,
  run,
  requestFence,
  isActive,
  refreshRun,
  dispatch,
}: UseNovelAutopilotCommandsOptions) {
  const mutationOwner = useMemo(
    () => ({
      projectId,
      coordinator: createNovelAutopilotMutationCoordinator(),
    }),
    [projectId],
  );
  const mutationCoordinator = mutationOwner.coordinator;
  const runMutationProjection = useMemo(() => (
    createNovelAutopilotMutationProjection<NovelAutopilotRunMutationResponse>({
    invalidateReads: requestFence.invalidate,
    dispatch,
    onSucceeded: (result) => {
      syncNovelAutopilotBackgroundTaskSummary(projectId, result.background_task);
      dispatch({ type: 'mutation_succeeded', run: result.run });
    },
  })), [dispatch, projectId, requestFence]);
  const createRunMutationProjection = useMemo(
    () => createNovelAutopilotMutationProjection<CreateNovelAutopilotRunResult>({
      invalidateReads: requestFence.invalidate,
      dispatch,
      onSucceeded: ({ response, snapshot }) => {
        syncNovelAutopilotBackgroundTaskSummary(projectId, response.background_task);
        dispatch({
          type: 'create_succeeded',
          run: response.run,
          steps: snapshot.steps,
          humanDecisions: snapshot.humanDecisions,
        });
      },
    }),
    [dispatch, projectId, requestFence],
  );

  const commitMutation = useCallback(async (
    operation: () => Promise<NovelAutopilotRunMutationResponse>,
    fallbackErrorMessage: string,
  ) => {
    const response = await mutationCoordinator.execute({
      operation,
      fallbackErrorMessage,
      isActive,
      ...runMutationProjection,
      afterSuccess: () => refreshRun(false),
    });
    return response.run;
  }, [isActive, mutationCoordinator, refreshRun, runMutationProjection]);

  const createRun = useCallback(async (request: CreateNovelAutopilotRunRequest) => {
    const result = await mutationCoordinator.execute({
      operation: async () => {
        const response = await novelAutopilotApi.createRun(projectId, request);
        const snapshot = await loadNovelAutopilotStepsForRun(
          novelAutopilotApi,
          projectId,
          response.run,
        );
        return { response, snapshot };
      },
      fallbackErrorMessage: '创建自动创作任务失败',
      isActive,
      ...createRunMutationProjection,
    });
    return result.response;
  }, [createRunMutationProjection, isActive, mutationCoordinator, projectId]);

  const requireRun = useCallback(() => {
    if (!run) {
      throw new Error('当前没有可控制的自动创作 Run');
    }
    return run;
  }, [run]);

  const pause = useCallback(() => {
    const currentRun = requireRun();
    return commitMutation(
      () => novelAutopilotApi.pauseRun(
        projectId,
        currentRun.id,
        { expected_version: currentRun.version },
      ),
      '暂停自动创作失败',
    );
  }, [commitMutation, projectId, requireRun]);

  const resume = useCallback(() => {
    const currentRun = requireRun();
    return commitMutation(
      () => novelAutopilotApi.resumeRun(
        projectId,
        currentRun.id,
        { expected_version: currentRun.version },
      ),
      '恢复自动创作失败',
    );
  }, [commitMutation, projectId, requireRun]);

  const cancel = useCallback(() => {
    const currentRun = requireRun();
    return commitMutation(
      () => novelAutopilotApi.cancelRun(
        projectId,
        currentRun.id,
        { expected_version: currentRun.version },
      ),
      '取消自动创作失败',
    );
  }, [commitMutation, projectId, requireRun]);

  const updateGuidance = useCallback((guidance: string) => {
    const currentRun = requireRun();
    return commitMutation(
      () => novelAutopilotApi.updateGuidance(projectId, currentRun.id, {
        expected_version: currentRun.version,
        guidance,
      }),
      '更新后续指导失败',
    );
  }, [commitMutation, projectId, requireRun]);

  const submitDecision = useCallback((
    decision: NovelAutopilotHumanDecision,
    guidance?: string,
  ) => {
    const currentRun = requireRun();
    return commitMutation(
      () => novelAutopilotApi.submitDecision(projectId, currentRun.id, {
        expected_version: currentRun.version,
        decision,
        ...(guidance?.trim() ? { guidance: guidance.trim() } : {}),
      }),
      '提交人工决定失败',
    );
  }, [commitMutation, projectId, requireRun]);

  return {
    createRun,
    pause,
    resume,
    cancel,
    updateGuidance,
    submitDecision,
  };
}
