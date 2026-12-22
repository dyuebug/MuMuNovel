import type { Chapter } from '../../types';

// 轻量列表省略正文。详情明确返回空值时，不能沿用列表里的旧标记。
export function hasChapterContent(chapter: {
  content?: string | null;
  has_content?: boolean;
}): boolean {
  return chapter.content === undefined
    ? chapter.has_content === true
    : Boolean(chapter.content?.trim());
}

// 兼容写入响应中的嵌套 data 和仍返回全文的旧版目录。
export function toChapterSummary(chapter: Chapter & { data?: unknown; success?: boolean }): Chapter {
  if (chapter.content === undefined && !('data' in chapter)) return chapter;

  const summary = { ...chapter };
  delete summary.data;
  delete summary.success;
  delete summary.content;
  if (chapter.content !== undefined) {
    summary.has_content = hasChapterContent(chapter);
    summary.content_preview = chapter.content?.slice(0, 151) ?? null;
  }
  return summary;
}
