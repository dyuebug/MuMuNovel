import type {
  BackgroundTaskRuntimeStatus,
  BackgroundTaskUpsertInput,
  NovelWorkflowPhase,
} from '../../types';

export type BackgroundTaskType =
  | 'novel_autopilot'
  | 'novel_book_autopilot'
  | 'chapters_batch_generate'
  | 'chapter_single_generate'
  | 'chapter_analysis'
  | 'chapter_regenerate'
  | 'chapter_partial_regenerate'
  | 'book_import_apply'
  | 'book_import_retry_failed_steps'
  | 'polish_text'
  | 'polish_batch'
  | 'inspiration_generate_options'
  | 'inspiration_refine_options'
  | 'inspiration_quick_generate'
  | 'careers_generate_system'
  | 'character_generate'
  | 'organization_generate'
  | 'world_regenerate'
  | 'outline_generate'
  | 'outline_expand'
  | 'outline_batch_expand'
  | 'wizard_world_building'
  | 'wizard_career_system'
  | 'wizard_characters'
  | 'wizard_outline'
  | 'unknown';

export type { BackgroundTaskRuntimeStatus } from '../../types';

export interface ConfirmedAutopilotWorkflowTransitionRequest {
  tool_name: 'transition_project_workflow';
  arguments: {
    expected_phase: NovelWorkflowPhase;
    target_phase: NovelWorkflowPhase;
    reason?: string;
    related_task_id?: string;
  };
  confirmed_by_user: true;
}

export interface BackgroundTaskStatus extends BackgroundTaskUpsertInput {
  task_type: BackgroundTaskType;
  project_id: string;
  status: BackgroundTaskRuntimeStatus;
  progress: number;
  message: string;
}

export type BackgroundTaskUpdate = BackgroundTaskUpsertInput;

export interface BackgroundTaskListResponse {
  total: number;
  items: BackgroundTaskStatus[];
}
