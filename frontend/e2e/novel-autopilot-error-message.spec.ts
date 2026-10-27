import { expect, test } from '@playwright/test';

import { resolveNovelAutopilotErrorMessage } from '../src/features/novel-autopilot/errorMessage';
import { getApiErrorMessage } from '../src/utils/httpError';

test.describe('novel autopilot error message', () => {
  test('resolves detail, client message, and fallback in strict priority order', () => {
    expect(resolveNovelAutopilotErrorMessage({
      response: { data: { detail: ' backend detail ' } },
      message: 'client message',
    }, 'fallback')).toBe(' backend detail ');
    expect(resolveNovelAutopilotErrorMessage({
      response: { data: { detail: '   ' } },
      message: 'client message',
    }, 'fallback')).toBe('client message');
    expect(resolveNovelAutopilotErrorMessage({ message: '   ' }, 'fallback')).toBe('fallback');
    expect(resolveNovelAutopilotErrorMessage('plain rejection', 'fallback')).toBe('fallback');
  });

  test('shares the same priority contract with the general API error helper', () => {
    expect(getApiErrorMessage({
      response: { data: { detail: 'server detail' } },
      message: 'client message',
    }, 'fallback')).toBe('server detail');
    expect(getApiErrorMessage(new Error('client message'), 'fallback')).toBe('client message');
    expect(getApiErrorMessage({ message: '   ' }, 'fallback')).toBe('fallback');
    expect(getApiErrorMessage(null, 'fallback')).toBe('fallback');
  });
});
