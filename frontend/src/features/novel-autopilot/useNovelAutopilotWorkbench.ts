import { useCallback, useReducer } from 'react';

import {
  initialNovelAutopilotWorkbenchState,
  novelAutopilotWorkbenchReducer,
} from './reducer';
import { useNovelAutopilotCommands } from './commands';
import { useNovelAutopilotRunSession } from './useNovelAutopilotRunSession';

export const useNovelAutopilotWorkbench = (projectId: string) => {
  const [state, dispatch] = useReducer(
    novelAutopilotWorkbenchReducer,
    initialNovelAutopilotWorkbenchState,
  );
  const session = useNovelAutopilotRunSession({
    projectId,
    run: state.run,
    dispatch,
  });
  const commands = useNovelAutopilotCommands({
    projectId,
    run: state.run,
    requestFence: session.requestFence,
    isActive: session.isActive,
    refreshRun: session.refresh,
    dispatch,
  });

  const dismissError = useCallback(() => {
    dispatch({ type: 'dismiss_error' });
  }, []);

  return {
    state,
    load: session.load,
    refresh: () => session.refresh(true),
    ...commands,
    dismissError,
  };
};
