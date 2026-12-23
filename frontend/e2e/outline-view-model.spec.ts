import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import {
  buildParsedOutlineViewData,
  getPreviewText,
  parseCharacterEntries,
  parseOutlineStructure,
} from '../src/features/outlines/viewModel';

test.describe('outline view model', () => {
  test('keeps outline parsing outside the page component', async () => {
    const [modelSource, pageSource] = await Promise.all([
      readFile(new URL('../src/features/outlines/viewModel.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/pages/outline/OutlinePage.tsx', import.meta.url), 'utf8'),
    ]);

    expect(modelSource).not.toMatch(/from ['"]react['"]/);
    expect(modelSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(pageSource).toContain("from '../../features/outlines/viewModel'");
    expect(pageSource).not.toMatch(/function parseOutlineStructure\b/);
    expect(pageSource).not.toMatch(/function parseCharacterEntries\b/);
  });

  test('normalizes legacy and typed character entries while rejecting invalid names', () => {
    expect(parseCharacterEntries([
      'Alice',
      { name: 'Bob', type: 'character' },
      { name: 'Guild', type: 'organization' },
      { name: 'Fallback', type: 'future-value' },
      { name: 42, type: 'character' },
      null,
    ])).toEqual([
      { name: 'Alice', type: 'character' },
      { name: 'Bob', type: 'character' },
      { name: 'Guild', type: 'organization' },
      { name: 'Fallback', type: 'character' },
    ]);
    expect(parseCharacterEntries(null)).toEqual([]);
  });

  test('fails closed for malformed and non-object structure JSON', () => {
    expect(parseOutlineStructure()).toEqual({});
    expect(parseOutlineStructure('{broken')).toEqual({});
    expect(parseOutlineStructure('null')).toEqual({});
    expect(parseOutlineStructure('[]')).toEqual({});
    expect(parseOutlineStructure('42')).toEqual({});
  });

  test('builds character and organization names from one parsed structure', () => {
    expect(buildParsedOutlineViewData(JSON.stringify({
      goal: 'Reach the tower',
      characters: [
        'Alice',
        { name: 'Guild', type: 'organization' },
        { name: false, type: 'character' },
      ],
    }))).toEqual({
      structureData: {
        goal: 'Reach the tower',
        characters: [
          'Alice',
          { name: 'Guild', type: 'organization' },
          { name: false, type: 'character' },
        ],
      },
      characterNames: ['Alice'],
      organizationNames: ['Guild'],
    });
  });

  test('normalizes whitespace and truncates preview text deterministically', () => {
    expect(getPreviewText(undefined, 10)).toBe('');
    expect(getPreviewText('  one\n two  ', 20)).toBe('one two');
    expect(getPreviewText('one two three', 7)).toBe('one two...');
  });
});
