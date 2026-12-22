import type { ExpansionPlanData } from '../../types';

function record(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) {
    throw new Error('Invalid chapter plan object');
  }
  return value as Record<string, unknown>;
}

function text(value: unknown): string {
  if (value == null) return '';
  if (typeof value !== 'string') throw new Error('Invalid chapter plan text');
  return value;
}

function strings(value: unknown): string[] {
  if (value == null) return [];
  if (!Array.isArray(value) || !value.every((item) => typeof item === 'string')) {
    throw new Error('Invalid chapter plan list');
  }
  return value;
}

export function parseChapterPlan(raw: string): ExpansionPlanData {
  // 旧版纯文本作为叙事目标，损坏的结构化数据不能自动降级为空计划。
  const source = raw.trim();
  const plan: Record<string, unknown> = source.startsWith('{') || source.startsWith('[')
    ? record(JSON.parse(source))
    : { narrative_goal: raw };
  const words = plan.estimated_words ?? 0;
  if (typeof words !== 'number' || !Number.isFinite(words)) throw new Error('Invalid word count');
  if (plan.scenes != null && !Array.isArray(plan.scenes)) throw new Error('Invalid chapter scenes');

  return {
    ...plan,
    key_events: strings(plan.key_events),
    character_focus: strings(plan.character_focus),
    emotional_tone: text(plan.emotional_tone),
    narrative_goal: text(plan.narrative_goal ?? plan.plot_summary),
    conflict_type: text(plan.conflict_type),
    estimated_words: words,
    scenes: plan.scenes?.map((item: unknown) => {
      const scene = record(item);
      return {
        ...scene,
        location: text(scene.location),
        characters: strings(scene.characters),
        purpose: text(scene.purpose),
      };
    }) ?? null,
  };
}
