import type {
  NovelAutopilotHumanDecision,
  NovelAutopilotRunStatus,
  NovelAutopilotStepRun,
} from './types';

export type NovelAutopilotHumanGateAction = NovelAutopilotHumanDecision | 'save_guidance';

export interface NovelAutopilotHumanGateViewModel {
  mode: 'paused' | 'waiting_human';
  title: string;
  message: string;
  candidateId: string | null;
  actions: readonly NovelAutopilotHumanGateAction[];
}

const WAITING_HUMAN_PROVIDER_FAILURE_PREFIXES = [
  'chapter_analysis_provider_',
  'chapter_repair_provider_',
] as const;

const WAITING_HUMAN_RESULT_INVALID_CODES = new Set([
  'chapter_analysis_result_invalid',
  'chapter_repair_result_invalid',
]);

const WAITING_HUMAN_CONTEXT_INVALID_CODES = new Set([
  'chapter_analysis_context_invalid',
  'chapter_repair_context_invalid',
]);

const isProviderFailureWaitingHumanCode = (errorCode: string) => (
  WAITING_HUMAN_PROVIDER_FAILURE_PREFIXES.some((prefix) => errorCode.startsWith(prefix))
);

const waitingHumanMessage = (candidateId: string | null, errorCode: string): string => {
  if (candidateId) {
    return '候选已保存，等待人工复核';
  }
  if (errorCode && isProviderFailureWaitingHumanCode(errorCode)) {
    return '模型 Provider 调用失败，未生成可供人工接受的候选';
  }
  if (WAITING_HUMAN_RESULT_INVALID_CODES.has(errorCode)) {
    return '模型返回的章节结果无效，未生成可供人工接受的候选';
  }
  if (WAITING_HUMAN_CONTEXT_INVALID_CODES.has(errorCode)) {
    return '章节上下文无效，未生成可供人工接受的候选';
  }
  return '自动流程正在等待人工决定';
};

export const buildNovelAutopilotHumanGateViewModel = ({
  runStatus,
  lastErrorCode,
  steps,
}: {
  runStatus: NovelAutopilotRunStatus;
  lastErrorCode: string | null;
  steps: readonly NovelAutopilotStepRun[];
}): NovelAutopilotHumanGateViewModel | null => {
  if (runStatus === 'paused') {
    return {
      mode: 'paused',
      title: '暂停期间指导',
      message: '流程已暂停，可以补充后续创作指导',
      candidateId: null,
      actions: ['save_guidance'],
    };
  }
  if (runStatus !== 'waiting_human') {
    return null;
  }

  // The API projects a waiting candidate only onto the final, latest step.
  const candidateId = steps.at(-1)?.candidate_id ?? null;
  return {
    mode: 'waiting_human',
    title: '人工质量门',
    message: waitingHumanMessage(candidateId, lastErrorCode ?? ''),
    candidateId,
    actions: candidateId
      ? ['accept', 'retry', 'repair', 'stop']
      : ['retry', 'repair', 'stop'],
  };
};
