import { createRoot } from 'react-dom/client';
import ChapterContentComparison from '../../src/components/ChapterContentComparison';

export function mountComparison(originalRevision?: string) {
  const root = createRoot(document.body.appendChild(document.createElement('div')));
  root.render(
    <ChapterContentComparison
      visible
      chapterId="comparison-1"
      projectId="project-1"
      chapterTitle="测试章节"
      originalContent="旧正文"
      originalRevision={originalRevision}
      newContent="待采纳正文"
      wordCount={5}
      applyButtonText="确认采纳测试正文"
      onClose={() => root.unmount()}
    />,
  );
}
