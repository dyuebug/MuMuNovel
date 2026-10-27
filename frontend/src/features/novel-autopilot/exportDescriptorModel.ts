import type { ProjectExportArtifactDescriptorV1 } from './types';

export type ExportDescriptorInvalidReason =
  | 'malformed_json'
  | 'invalid_shape'
  | 'unsupported_schema'
  | 'invalid_project_id'
  | 'project_mismatch'
  | 'invalid_format'
  | 'invalid_filename'
  | 'invalid_content_type'
  | 'invalid_content_digest'
  | 'invalid_chapter_count'
  | 'invalid_total_word_count';

export type ParsedProjectExportDescriptor =
  | { status: 'valid'; descriptor: ProjectExportArtifactDescriptorV1 }
  | { status: 'invalid'; reason: ExportDescriptorInvalidReason };

const SHA256_DIGEST_PATTERN = /^sha256:[0-9a-f]{64}$/;

const isRecord = (value: unknown): value is Record<string, unknown> => (
  typeof value === 'object' && value !== null && !Array.isArray(value)
);

const isNonEmptyString = (value: unknown): value is string => (
  typeof value === 'string' && value.trim().length > 0
);

const isNonNegativeSafeInteger = (value: unknown): value is number => (
  typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
);

export const parseProjectExportDescriptor = (
  value: string,
  expectedProjectId: string,
): ParsedProjectExportDescriptor => {
  let candidate: unknown;
  try {
    candidate = JSON.parse(value);
  } catch {
    return { status: 'invalid', reason: 'malformed_json' };
  }

  if (!isRecord(candidate)) {
    return { status: 'invalid', reason: 'invalid_shape' };
  }
  if (candidate.schema_version !== 'project-export-artifact/v1') {
    return { status: 'invalid', reason: 'unsupported_schema' };
  }
  if (!isNonEmptyString(candidate.project_id)) {
    return { status: 'invalid', reason: 'invalid_project_id' };
  }
  if (candidate.project_id !== expectedProjectId) {
    return { status: 'invalid', reason: 'project_mismatch' };
  }
  if (candidate.format !== 'txt') {
    return { status: 'invalid', reason: 'invalid_format' };
  }
  if (!isNonEmptyString(candidate.filename)) {
    return { status: 'invalid', reason: 'invalid_filename' };
  }
  if (candidate.content_type !== 'text/plain; charset=utf-8') {
    return { status: 'invalid', reason: 'invalid_content_type' };
  }
  if (
    typeof candidate.content_digest !== 'string'
    || !SHA256_DIGEST_PATTERN.test(candidate.content_digest)
  ) {
    return { status: 'invalid', reason: 'invalid_content_digest' };
  }
  if (!isNonNegativeSafeInteger(candidate.chapter_count)) {
    return { status: 'invalid', reason: 'invalid_chapter_count' };
  }
  if (!isNonNegativeSafeInteger(candidate.total_word_count)) {
    return { status: 'invalid', reason: 'invalid_total_word_count' };
  }

  return {
    status: 'valid',
    descriptor: {
      schema_version: candidate.schema_version,
      project_id: candidate.project_id,
      format: candidate.format,
      filename: candidate.filename,
      content_type: candidate.content_type,
      content_digest: candidate.content_digest,
      chapter_count: candidate.chapter_count,
      total_word_count: candidate.total_word_count,
    },
  };
};
