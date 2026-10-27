import type { InspirationContext, InspirationStep } from '../../services/modules/inspiration';

export const normalizeInspirationContext = (value: unknown): InspirationContext | undefined => {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return undefined;
  const record = value as Record<string, unknown>;
  return {
    initial_idea: typeof record.initial_idea === 'string' ? record.initial_idea : undefined,
    title: typeof record.title === 'string' ? record.title : undefined,
    description: typeof record.description === 'string' ? record.description : undefined,
    theme: typeof record.theme === 'string' ? record.theme : undefined,
    preferences: normalizeInspirationPreferences(record.preferences),
  };
};

export const normalizeInspirationPreferences = (value: unknown): string[] => (
  Array.isArray(value)
    ? value.filter((item): item is string => typeof item === 'string')
      .map((item) => Array.from(item.trim()).slice(0, 1000).join(''))
      .filter(Boolean)
      .slice(-12)
    : []
);

export const appendInspirationPreference = (value: unknown, feedback: string): string[] => (
  normalizeInspirationPreferences([...normalizeInspirationPreferences(value), feedback])
);

export const buildInspirationContext = (
  context: InspirationContext,
  preferences: unknown,
  messages: Array<{ type: string; step?: string; options?: string[] }>,
  step: InspirationStep,
): InspirationContext => ({
  ...context,
  preferences: normalizeInspirationPreferences(preferences),
  recent_options: messages
    .filter((item) => item.type === 'ai' && item.step === step)
    .flatMap((item) => item.options ?? [])
    .map((item) => Array.from(item.trim()).slice(0, 500).join(''))
    .filter(Boolean)
    .slice(-18),
});
