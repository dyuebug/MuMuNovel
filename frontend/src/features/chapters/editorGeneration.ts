import type { ChapterUpdate } from '../../types';
import type { GenerateChapterContentCompletionResult, GeneratedChapterSnapshot } from './workflows/generationRuntime';

// 只允许未修改的表单接收生成结果。恢复的草稿和程序化回填都不能依赖 touched 判断。
export function generatedEditorPatch(
  base: GeneratedChapterSnapshot,
  draft: ChapterUpdate,
  result: GenerateChapterContentCompletionResult,
): ChapterUpdate | undefined {
  if (!result.content || !base.revision || draft.expected_revision !== base.revision
      || draft.content !== (base.content ?? '') || draft.title !== base.title) return;

  if (result.content_source === 'candidate_draft') return { content: result.content };
  const saved = result.savedChapter;
  if (!saved?.revision || saved.id !== base.id || saved.project_id !== base.project_id
      || saved.content !== result.content) return;

  return { title: saved.title, content: result.content, expected_revision: saved.revision };
}
