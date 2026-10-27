export * from '../../types/novelAutopilot';

import type { NovelAutopilotRunStatus } from '../../types/novelAutopilot';

export const isNovelAutopilotRunTerminal = (status: NovelAutopilotRunStatus) => (
  status === 'completed' || status === 'failed' || status === 'cancelled'
);
