export interface OutlineSceneInfo {
  location: string;
  characters: string[];
  purpose: string;
}

export interface OutlineCharacterEntry {
  name: string;
  type: 'character' | 'organization';
}

export interface OutlineStructureData {
  key_events?: string[];
  key_points?: string[];
  characters_involved?: string[];
  characters?: unknown[];
  scenes?: string[] | OutlineSceneInfo[];
  emotion?: string;
  goal?: string;
}

export interface ParsedOutlineViewData {
  structureData: OutlineStructureData;
  characterNames: string[];
  organizationNames: string[];
}

const isRecord = (value: unknown): value is Record<string, unknown> => (
  typeof value === 'object' && value !== null && !Array.isArray(value)
);

export function parseCharacterEntries(characters: unknown): OutlineCharacterEntry[] {
  if (!Array.isArray(characters)) {
    return [];
  }
  return characters.flatMap((entry): OutlineCharacterEntry[] => {
    if (typeof entry === 'string') {
      return [{ name: entry, type: 'character' }];
    }
    if (!isRecord(entry) || typeof entry.name !== 'string') {
      return [];
    }
    return [{
      name: entry.name,
      type: entry.type === 'organization' ? 'organization' : 'character',
    }];
  });
}

export function parseOutlineStructure(structure?: string): OutlineStructureData {
  if (!structure) {
    return {};
  }
  try {
    const parsed: unknown = JSON.parse(structure);
    return isRecord(parsed) ? parsed as OutlineStructureData : {};
  } catch {
    return {};
  }
}

export function buildParsedOutlineViewData(structure?: string): ParsedOutlineViewData {
  const structureData = parseOutlineStructure(structure);
  const entries = parseCharacterEntries(structureData.characters);
  return {
    structureData,
    characterNames: entries
      .filter((entry) => entry.type === 'character')
      .map((entry) => entry.name),
    organizationNames: entries
      .filter((entry) => entry.type === 'organization')
      .map((entry) => entry.name),
  };
}

export function getPreviewText(text: string | undefined, maxLength: number): string {
  if (!text) {
    return '';
  }
  const normalizedText = text.replace(/\s+/g, ' ').trim();
  if (normalizedText.length <= maxLength) {
    return normalizedText;
  }
  return `${normalizedText.slice(0, maxLength).trimEnd()}...`;
}
