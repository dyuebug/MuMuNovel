import type {
  NovelAutopilotHumanDecisionEvent,
  NovelAutopilotStepRun,
  NovelAutopilotStepType,
} from './types';

export type AutopilotProjectDataSource =
  | 'project'
  | 'careers'
  | 'characters'
  | 'outlines'
  | 'chapters';

export interface AutopilotProjectDataRevision {
  key: string;
  sources: readonly AutopilotProjectDataSource[];
  sourceFingerprints: Readonly<Partial<Record<AutopilotProjectDataSource, string>>>;
}

const PROJECT_DATA_SOURCE_ORDER: readonly AutopilotProjectDataSource[] = [
  'project',
  'careers',
  'characters',
  'outlines',
  'chapters',
];

const PROJECT_DATA_SOURCE_POLICY = {
  validate: [],
  foundation: ['project'],
  world_building: ['project'],
  career_design: ['careers'],
  character_design: ['careers', 'characters'],
  organization_design: ['characters'],
  outline: ['project', 'outlines', 'chapters'],
  outline_expand: ['project', 'outlines', 'chapters'],
  chapter_generate: ['project', 'chapters'],
  chapter_analyze: ['careers', 'characters', 'chapters'],
  chapter_repair: ['project', 'chapters'],
  book_review: [],
  book_polish: ['project', 'chapters'],
  export: [],
} as const satisfies Record<
  NovelAutopilotStepType,
  readonly AutopilotProjectDataSource[]
>;

const ACCEPTED_DECISION_SOURCES: readonly AutopilotProjectDataSource[] = [
  'project',
  'chapters',
];

export const buildAutopilotProjectDataRevision = (
  steps: NovelAutopilotStepRun[],
  humanDecisions: NovelAutopilotHumanDecisionEvent[],
): AutopilotProjectDataRevision | null => {
  const terminalWrites = steps
    .filter((step) => PROJECT_DATA_SOURCE_POLICY[step.step_type].length > 0)
    .filter((step) => step.status !== 'queued' && step.status !== 'running')
    .sort((left, right) => left.id.localeCompare(right.id));
  const decisions = humanDecisions
    .filter((decision) => decision.decision === 'accept')
    .map((decision) => ({
      id: decision.id,
      decision: decision.decision,
      runVersionAfter: decision.run_version_after,
      createdAt: decision.created_at,
    }))
    .sort((left, right) => left.id.localeCompare(right.id));

  if (!terminalWrites.length && !decisions.length) {
    return null;
  }

  const sourceFingerprints: Partial<Record<AutopilotProjectDataSource, string>> = {};
  PROJECT_DATA_SOURCE_ORDER.forEach((source) => {
    const writes = terminalWrites
      .filter((step) => (
        (PROJECT_DATA_SOURCE_POLICY[step.step_type] as readonly AutopilotProjectDataSource[])
          .includes(source)
      ))
      .map((step) => ({
        id: step.id,
        stepType: step.step_type,
        status: step.status,
        qualityDecision: step.quality_decision,
        errorCode: step.error_code,
        updatedAt: step.updated_at,
      }));
    const sourceDecisions = ACCEPTED_DECISION_SOURCES.includes(source)
      ? decisions
      : [];
    if (!writes.length && !sourceDecisions.length) {
      return;
    }
    sourceFingerprints[source] = JSON.stringify({
      writes,
      decisions: sourceDecisions,
    });
  });
  const sources = PROJECT_DATA_SOURCE_ORDER.filter(
    (source) => sourceFingerprints[source] !== undefined,
  );

  return {
    key: JSON.stringify(sourceFingerprints),
    sources,
    sourceFingerprints,
  };
};
