import type {
  NovelAutopilotHumanDecisionEvent,
  NovelAutopilotStepRun,
} from './types';

export type NovelAutopilotTimelineRow =
  | {
    id: string;
    kind: 'step';
    occurredAt: string;
    step: NovelAutopilotStepRun;
  }
  | {
    id: string;
    kind: 'human_decision';
    occurredAt: string;
    decision: NovelAutopilotHumanDecisionEvent;
    sourceStep: NovelAutopilotStepRun | null;
  };

const eventKindOrder: Record<NovelAutopilotTimelineRow['kind'], number> = {
  step: 0,
  human_decision: 1,
};

const parsedTimestamp = (value: string): number | null => {
  const timestamp = Date.parse(value);
  return Number.isNaN(timestamp) ? null : timestamp;
};

const compareTimelineRows = (
  left: NovelAutopilotTimelineRow,
  right: NovelAutopilotTimelineRow,
): number => {
  const leftTime = parsedTimestamp(left.occurredAt);
  const rightTime = parsedTimestamp(right.occurredAt);

  if (leftTime !== null && rightTime !== null) {
    const timeOrder = leftTime - rightTime;
    if (timeOrder !== 0) {
      return timeOrder;
    }
  } else if (leftTime !== null) {
    return -1;
  } else if (rightTime !== null) {
    return 1;
  } else {
    const timestampOrder = left.occurredAt.localeCompare(right.occurredAt);
    if (timestampOrder !== 0) {
      return timestampOrder;
    }
  }

  return eventKindOrder[left.kind] - eventKindOrder[right.kind]
    || left.id.localeCompare(right.id);
};

export const buildNovelAutopilotTimelineRows = (
  steps: readonly NovelAutopilotStepRun[],
  humanDecisions: readonly NovelAutopilotHumanDecisionEvent[],
): NovelAutopilotTimelineRow[] => {
  const stepsById = new Map(steps.map((step) => [step.id, step]));
  const rows: NovelAutopilotTimelineRow[] = [
    ...steps.map((step): NovelAutopilotTimelineRow => ({
      id: `step:${step.id}`,
      kind: 'step',
      occurredAt: step.completed_at ?? step.started_at ?? step.created_at,
      step,
    })),
    ...humanDecisions.map((decision): NovelAutopilotTimelineRow => ({
      id: `human-decision:${decision.id}`,
      kind: 'human_decision',
      occurredAt: decision.created_at,
      decision,
      sourceStep: decision.source_step_id
        ? stepsById.get(decision.source_step_id) ?? null
        : null,
    })),
  ];

  return rows.sort(compareTimelineRows);
};
