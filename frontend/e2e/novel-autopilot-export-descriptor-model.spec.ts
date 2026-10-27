import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import { parseProjectExportDescriptor } from '../src/features/novel-autopilot/exportDescriptorModel';

const projectId = 'project-1';

const buildDescriptor = () => ({
  schema_version: 'project-export-artifact/v1',
  project_id: projectId,
  format: 'txt',
  filename: 'Novel.txt',
  content_type: 'text/plain; charset=utf-8',
  content_digest: `sha256:${'a'.repeat(64)}`,
  chapter_count: 12,
  total_word_count: 86_000,
});

const parse = (descriptor: unknown, expectedProjectId = projectId) => (
  parseProjectExportDescriptor(JSON.stringify(descriptor), expectedProjectId)
);

test.describe('novel autopilot export descriptor model', () => {
  test('keeps parsing and rendering behind explicit ownership boundaries', async () => {
    const [modelSource, componentSource, workbenchSource] = await Promise.all([
      readFile(new URL('../src/features/novel-autopilot/exportDescriptorModel.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/NovelAutopilotExportSummary.tsx', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/NovelAutopilotWorkbench.tsx', import.meta.url), 'utf8'),
    ]);

    expect(modelSource).not.toMatch(/from ['"](?:react|antd|@ant-design\/icons)['"]/);
    expect(modelSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(componentSource).toContain("from './exportDescriptorModel'");
    expect(componentSource).not.toContain("from './NovelAutopilotWorkbench'");
    expect(workbenchSource).toContain("from './NovelAutopilotExportSummary'");
    expect(workbenchSource).not.toMatch(/const (?:parseExportDescriptor|ExportSummary)\b/);
  });

  test('returns a fully reconstructed descriptor for valid production data', () => {
    expect(parse(buildDescriptor())).toEqual({
      status: 'valid',
      descriptor: buildDescriptor(),
    });
  });

  test('rejects malformed JSON and non-object JSON values', () => {
    expect(parseProjectExportDescriptor('{', projectId)).toEqual({
      status: 'invalid',
      reason: 'malformed_json',
    });
    expect(parse(null)).toEqual({ status: 'invalid', reason: 'invalid_shape' });
    expect(parse([])).toEqual({ status: 'invalid', reason: 'invalid_shape' });
  });

  test('rejects missing and mismatched project ownership', () => {
    const withoutProjectId: Partial<ReturnType<typeof buildDescriptor>> = buildDescriptor();
    delete withoutProjectId.project_id;

    expect(parse(withoutProjectId)).toEqual({
      status: 'invalid',
      reason: 'invalid_project_id',
    });
    expect(parse({ ...buildDescriptor(), project_id: 'another-project' })).toEqual({
      status: 'invalid',
      reason: 'project_mismatch',
    });
  });

  test('rejects missing and unsupported content types', () => {
    const withoutContentType: Partial<ReturnType<typeof buildDescriptor>> = buildDescriptor();
    delete withoutContentType.content_type;

    expect(parse(withoutContentType)).toEqual({
      status: 'invalid',
      reason: 'invalid_content_type',
    });
    expect(parse({ ...buildDescriptor(), content_type: 'text/plain' })).toEqual({
      status: 'invalid',
      reason: 'invalid_content_type',
    });
  });

  test('rejects empty filenames and non-production digests', () => {
    expect(parse({ ...buildDescriptor(), filename: '  ' })).toEqual({
      status: 'invalid',
      reason: 'invalid_filename',
    });
    expect(parse({ ...buildDescriptor(), content_digest: 'sha256:not-a-digest' })).toEqual({
      status: 'invalid',
      reason: 'invalid_content_digest',
    });
    expect(parse({ ...buildDescriptor(), content_digest: `sha256:${'A'.repeat(64)}` })).toEqual({
      status: 'invalid',
      reason: 'invalid_content_digest',
    });
  });

  test('rejects negative, fractional, non-finite, and unsafe counts', () => {
    for (const chapterCount of [-1, 1.5, Number.POSITIVE_INFINITY, Number.MAX_SAFE_INTEGER + 1]) {
      expect(parse({ ...buildDescriptor(), chapter_count: chapterCount })).toEqual({
        status: 'invalid',
        reason: 'invalid_chapter_count',
      });
    }
    for (const totalWordCount of [-1, 1.5, Number.NEGATIVE_INFINITY, Number.MAX_SAFE_INTEGER + 1]) {
      expect(parse({ ...buildDescriptor(), total_word_count: totalWordCount })).toEqual({
        status: 'invalid',
        reason: 'invalid_total_word_count',
      });
    }
  });
});
