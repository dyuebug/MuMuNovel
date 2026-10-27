import { expect, test } from '@playwright/test';

import { resolveDownloadFilename } from '../src/services/core/fileDownload';

test.describe('file download contract', () => {
  test('prefers RFC 5987 UTF-8 filenames', () => {
    expect(resolveDownloadFilename(
      "attachment; filename*=UTF-8''%E8%A7%92%E8%89%B2%E5%AF%BC%E5%87%BA.json",
      'fallback.json',
    )).toBe('角色导出.json');
  });

  test('supports quoted legacy filenames and fallback values', () => {
    expect(resolveDownloadFilename('attachment; filename="characters.json"', 'fallback.json'))
      .toBe('characters.json');
    expect(resolveDownloadFilename(undefined, 'fallback.json')).toBe('fallback.json');
  });
});
