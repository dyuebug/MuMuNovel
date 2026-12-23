import type { ChapterSingleGeneratePayload } from '../../../services/modules/chapterSingleTasks';
import type {
  ChapterBatchGenerateStatusResponse,
  ChapterSingleGenerateResponse,
} from '../../../services/modules/chapterTaskTypes';
import type {
  Chapter,
  ChapterCandidateDraft,
  CreativeMode,
  PlotStage,
  QualityPreset,
  StoryFocus,
} from '../../../types';
import { StaleChapterTaskReadError } from '../../background-tasks/trackedResponseGuard';
import { resolveBatchProgressPercent } from '../batch-generation/progressProjection';
import { formatActiveStoryRepairLabel } from '../../../utils/activeStoryRepair';
import { MAX_CONSECUTIVE_TASK_POLL_ERRORS } from '../../../utils/taskPolling';

export interface GenerateChapterContentStreamOptions {
  chapterId: string;
  projectId?: string;
  refreshGenerationData: () => Promise<unknown>;
  isSessionActive?: () => boolean;
  onProgress?: (content: string) => void;
  onChunk?: (content: string) => void;
  onReasoningChunk?: (content: string) => void;
  styleId?: number;
  targetWordCount?: number;
  onProgressUpdate?: (message: string, progress: number) => void;
  model?: string;
  narrativePerspective?: string;
  creativeMode?: CreativeMode;
  storyFocus?: StoryFocus;
  plotStage?: PlotStage;
  storyCreationBrief?: string;
  qualityPreset?: QualityPreset;
  qualityNotes?: string;
  storyRepairSummary?: string;
  storyRepairTargets?: string[];
  storyPreserveStrengths?: string[];
}

export type GeneratedChapterSnapshot = Pick<Chapter, 'id' | 'project_id' | 'title' | 'revision' | 'content'>;

export interface GenerateChapterContentCompletionResult {
  savedChapter?: GeneratedChapterSnapshot;
  content: string;
  content_source: 'chapter' | 'candidate_draft';
  analysis_task_id?: string;
  generation_task_id: string;
}

export interface GenerateChapterContentStreamResult {
  generation_task_id: string;
  analysis_task_id: undefined;
  completion: Promise<GenerateChapterContentCompletionResult>;
}

export interface ChapterGenerationRuntimePort {
  createTask: (
    chapterId: string,
    payload: ChapterSingleGeneratePayload,
    projectId?: string,
  ) => Promise<ChapterSingleGenerateResponse>;
  getTaskStatus: (
    taskId: string,
    projectId?: string,
    guard?: () => boolean,
  ) => Promise<ChapterBatchGenerateStatusResponse>;
  getChapter: (chapterId: string) => Promise<GeneratedChapterSnapshot>;
  getCandidateDraftContent: (
    chapterId: string,
  ) => Promise<Pick<ChapterCandidateDraft, 'content' | 'content_preview'> | null>;
  fetchStream: (url: string, init: RequestInit) => Promise<Response>;
  wait: (milliseconds: number) => Promise<void>;
  getTrackedCancellationMessage: (taskId: string) => string | null | Promise<string | null>;
  scheduleRefresh: (callback: () => void) => void;
}

const formatQualityMessage = (metrics: {
  overall_score?: unknown;
  conflict_chain_hit_rate?: unknown;
  rule_grounding_hit_rate?: unknown;
} | null | undefined): string | null => {
  if (!metrics) return null;
  const overall = Number(metrics.overall_score ?? 0).toFixed(1);
  const conflict = Number(metrics.conflict_chain_hit_rate ?? 0).toFixed(1);
  const rule = Number(metrics.rule_grounding_hit_rate ?? 0).toFixed(1);
  return `Score ${overall} | Conflict ${conflict}% | Grounding ${rule}%`;
};

const resolveCandidateDraftContent = async (
  chapterId: string,
  latestCandidateDraftSummary: Record<string, unknown> | null,
  port: ChapterGenerationRuntimePort,
): Promise<Pick<GenerateChapterContentCompletionResult, 'content' | 'content_source' | 'savedChapter'>> => {
  const savedChapter = await port.getChapter(chapterId);
  if (savedChapter.id !== chapterId) throw new Error('Unexpected chapter in generation result');
  const latestContent = savedChapter.content ?? '';

  if (latestContent.trim()) {
    return {
      content: latestContent,
      content_source: 'chapter', savedChapter,
    };
  }

  const rawCandidateFullContent = latestCandidateDraftSummary?.content;
  const rawCandidatePreviewContent = latestCandidateDraftSummary?.content_preview;
  const candidateFullContent = typeof rawCandidateFullContent === 'string'
    ? rawCandidateFullContent.trim()
    : '';
  const candidatePreviewContent = typeof rawCandidatePreviewContent === 'string'
    ? rawCandidatePreviewContent.trim()
    : '';
  const sseFallbackContent = candidateFullContent || candidatePreviewContent;

  if (sseFallbackContent) {
    return {
      content: sseFallbackContent,
      content_source: 'candidate_draft',
    };
  }

  try {
    const candidateDraft = await port.getCandidateDraftContent(chapterId);
    const candidateDraftFullContent = typeof candidateDraft?.content === 'string'
      ? candidateDraft.content.trim()
      : '';
    const candidateDraftPreviewContent = typeof candidateDraft?.content_preview === 'string'
      ? candidateDraft.content_preview.trim()
      : '';
    const fallbackContent = candidateDraftFullContent || candidateDraftPreviewContent;

    if (fallbackContent) {
      return {
        content: fallbackContent,
        content_source: 'candidate_draft',
      };
    }
  } catch (candidateDraftError) {
    console.warn('Failed to load candidate draft fallback:', candidateDraftError);
  }

  return {
    content: latestContent,
    content_source: 'chapter', savedChapter,
  };
};

export async function startChapterGenerationWorkflow({
  chapterId,
  projectId,
  refreshGenerationData,
  isSessionActive = () => true,
  onProgress,
  onChunk,
  onReasoningChunk,
  styleId,
  targetWordCount,
  onProgressUpdate,
  model,
  narrativePerspective,
  creativeMode,
  storyFocus,
  plotStage,
  storyCreationBrief,
  qualityPreset,
  qualityNotes,
  storyRepairSummary,
  storyRepairTargets,
  storyPreserveStrengths,
}: GenerateChapterContentStreamOptions,
port: ChapterGenerationRuntimePort,
): Promise<GenerateChapterContentStreamResult> {
  const assertSessionActive = () => {
    if (!isSessionActive()) throw new Error('Chapter generation session expired.');
  };
  assertSessionActive();
  const startResult = await port.createTask(
    chapterId,
    {
      style_id: styleId,
      target_word_count: targetWordCount,
      model,
      narrative_perspective: narrativePerspective,
      creative_mode: creativeMode,
      story_focus: storyFocus,
      plot_stage: plotStage,
      story_creation_brief: storyCreationBrief,
      quality_preset: qualityPreset,
      quality_notes: qualityNotes,
      story_repair_summary: storyRepairSummary,
      story_repair_targets: storyRepairTargets,
      story_preserve_strengths: storyPreserveStrengths,
    },
    projectId,
  );

  const taskId = startResult.task_id;
  if (!taskId) {
    throw new Error('Missing generation task_id in response');
  }

  assertSessionActive();
  const assertTaskActive = async () => {
    assertSessionActive();
    const cancellation = await port.getTrackedCancellationMessage(taskId);
    assertSessionActive();
    if (cancellation) throw new Error(cancellation);
  };

  onProgressUpdate?.(startResult.message || 'Generation task started.', 5);

  const completion = (async (): Promise<GenerateChapterContentCompletionResult> => {
    let fullContent = '';
    let streamEnded = false;
    let reconnectAttempts = 0;
    let latestAnalysisTaskId: string | undefined;
    let latestCandidateDraftSummary: Record<string, unknown> | null = null;
    const streamAbortController = new AbortController();

    const readStream = async () => {
      streamEnded = false;
      try {
        const streamResponse = await port.fetchStream(`/api/chapters/batch-generate/${taskId}/stream`, {
          method: 'GET',
          signal: streamAbortController.signal,
        });

        if (!streamResponse.ok || !streamResponse.body) {
          return;
        }

        const reader = streamResponse.body.getReader();
        const decoder = new TextDecoder();
        let buffer = '';

        while (true) {
          const { done, value } = await reader.read();
          if (done || streamAbortController.signal.aborted) break;
          if (!isSessionActive() || await port.getTrackedCancellationMessage(taskId)) {
            streamAbortController.abort();
            return;
          }
          if (streamAbortController.signal.aborted || !isSessionActive()) return;

          buffer += decoder.decode(value, { stream: true });
          const lines = buffer.split(/\r?\n\r?\n/);
          buffer = lines.pop() || '';

          for (const line of lines) {
            if (line.trim() === '' || line.startsWith(':')) continue;
            const dataMatch = line.match(/^data: *(.+)$/m);
            if (!dataMatch) continue;

            try {
              const message = JSON.parse(dataMatch[1]);

              if (message.type === 'chunk' && typeof message.content === 'string' && message.content) {
                onChunk?.(message.content);
                fullContent += message.content;
                onProgress?.(fullContent);
              } else if (message.type === 'reasoning_chunk' && typeof message.content === 'string' && message.content) {
                onReasoningChunk?.(message.content);
              } else if (message.type === 'progress') {
                onProgressUpdate?.(message.message || 'Generating chapter...', message.progress || 0);
              } else if (message.type === 'chapter_start') {
                onProgressUpdate?.(
                  `Generating chapter ${message.chapter_number || ''}...`,
                  message.progress || 15,
                );
              } else if (message.type === 'analysis_started') {
                if (typeof message.task_id === 'string' && message.task_id.trim()) {
                  latestAnalysisTaskId = message.task_id.trim();
                }
                onProgressUpdate?.(message.message || 'Starting quality analysis...', message.progress || 85);
              } else if (message.type === 'quality_metrics') {
                const qualityMessage = formatQualityMessage(message);
                if (qualityMessage) {
                  onProgressUpdate?.(qualityMessage, 92);
                }
              } else if (message.type === 'quality_gate_retry' || message.type === 'quality_gate_blocked') {
                onProgressUpdate?.(
                  message.message
                    || (message.type === 'quality_gate_blocked'
                      ? 'Quality gate blocked the current draft.'
                      : 'Retrying generation after quality gate feedback.'),
                  message.progress || (message.type === 'quality_gate_blocked' ? 95 : 74),
                );
              } else if (message.type === 'result') {
                const resultPayload = typeof message.data === 'object' && message.data !== null
                  ? message.data as Record<string, unknown>
                  : message as Record<string, unknown>;
                if (typeof resultPayload.analysis_task_id === 'string' && resultPayload.analysis_task_id.trim()) {
                  latestAnalysisTaskId = resultPayload.analysis_task_id.trim();
                }
                if (typeof resultPayload.candidate_draft === 'object' && resultPayload.candidate_draft !== null) {
                  latestCandidateDraftSummary = resultPayload.candidate_draft as Record<string, unknown>;
                }
              } else if (message.type === 'error') {
                // 流超时或中断后仍以任务状态为准，避免把连接故障当成生成失败。
                await reader.cancel();
                return;
              }
            } catch (parseError) {
              console.error('Failed to parse chapter generation SSE message:', parseError);
            }
          }
        }
      } catch (streamError) {
        const error = streamError as Error;
        if (error.name !== 'AbortError') {
          console.warn('Chapter generation SSE stream ended unexpectedly:', error.message);
        }
      } finally {
        streamEnded = true;
      }
    };
    void readStream();

    try {
      const maxPollCount = 900;
      let pollCount = 0;
      let consecutivePollErrors = 0;

      while (pollCount < maxPollCount) {
        await port.wait(2000);
        pollCount += 1;

        await assertTaskActive();

        let taskStatus: ChapterBatchGenerateStatusResponse;
        try {
          taskStatus = await port.getTaskStatus(taskId, projectId, isSessionActive);
          if (taskStatus.batch_id !== taskId) throw new Error('Unexpected chapter generation task id.');
          consecutivePollErrors = 0;
        } catch (pollError) {
          await assertTaskActive();
          if (pollError instanceof StaleChapterTaskReadError) continue;
          consecutivePollErrors += 1;
          if (consecutivePollErrors < MAX_CONSECUTIVE_TASK_POLL_ERRORS) {
            console.warn('Polling chapter generation task failed; retrying.', pollError);
            continue;
          }
          throw pollError;
        }

        await assertTaskActive();
        // 仅对仍在生成的任务重连原订阅。重试节奏沿用串行轮询，不重复创建任务。
        if (streamEnded && reconnectAttempts < 3 && (taskStatus.status === 'running' || taskStatus.status === 'pending')) {
          reconnectAttempts += 1;
          void readStream();
        }
        const activeRepairStrategyLabel = formatActiveStoryRepairLabel(taskStatus.active_story_repair_payload);

        if (taskStatus.status === 'pending') {
          onProgressUpdate?.(
            `Waiting for chapter generation to start...${activeRepairStrategyLabel ? ` | ${activeRepairStrategyLabel}` : ''}`,
            resolveBatchProgressPercent(taskStatus),
          );
          continue;
        }

        if (taskStatus.status === 'running') {
          const retrySuffix = taskStatus.current_retry_count
            ? ` | retry ${taskStatus.current_retry_count}`
            : '';
          const qualityMessage = formatQualityMessage(taskStatus.latest_quality_metrics);
          if (qualityMessage) {
            onProgressUpdate?.(
              `${qualityMessage} | Quality review in progress${retrySuffix}${activeRepairStrategyLabel ? ` | ${activeRepairStrategyLabel}` : ''}`,
              resolveBatchProgressPercent(taskStatus),
            );
          } else {
            onProgressUpdate?.(
              `Generating content...${retrySuffix}${activeRepairStrategyLabel ? ` | ${activeRepairStrategyLabel}` : ''}`,
              resolveBatchProgressPercent(taskStatus),
            );
          }
          continue;
        }

        if (taskStatus.status === 'failed') {
          throw new Error(taskStatus.error_message || 'Generation task failed.');
        }

        if (taskStatus.status === 'cancelled') {
          throw new Error('Generation task was cancelled.');
        }

        if (taskStatus.status === 'completed') {
          onProgressUpdate?.('Finalizing chapter content...', 95);

          streamAbortController.abort();
          port.scheduleRefresh(() => {
            if (!isSessionActive()) return;
            void refreshGenerationData().catch((refreshError) => {
              console.error('Failed to refresh project data after single chapter generation.', refreshError);
            });
          });
          const result = await resolveCandidateDraftContent(
            chapterId,
            latestCandidateDraftSummary,
            port,
          );

          await assertTaskActive();
          const { content: finalContent, content_source: contentSource } = result;
          if (onProgress && finalContent !== fullContent) {
            onProgress(finalContent);
          }

          onProgressUpdate?.(
            contentSource === 'candidate_draft'
              ? 'Generation completed. Candidate draft is ready for review.'
              : 'Generation completed.',
            100,
          );

          return {
            ...result,
            analysis_task_id: latestAnalysisTaskId,
            generation_task_id: taskId,
          };
        }
      }

      throw new Error('Chapter generation timed out while waiting for completion.');
    } finally {
      streamAbortController.abort();
    }
  })();

  return {
    generation_task_id: taskId,
    analysis_task_id: undefined,
    completion,
  };
}
