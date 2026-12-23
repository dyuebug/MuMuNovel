import { lazy, Suspense } from 'react';
import { Modal } from 'antd';
import type { ChapterEditorModalContentData } from './ChapterEditorModalContent';
import WorkflowEntryFallback from '../../../components/WorkflowEntryFallback';

const LazyChapterEditorModalContent = lazy(() => import('./ChapterEditorModalContent'));

export default function ChapterEditorModalEntry({ content }: { content: ChapterEditorModalContentData | null }) {
  if (!content) return null;
  const { isMobile, onCloseEditor } = content;

  return (
    <Modal
      title="编辑章节内容"
      open
      onCancel={onCloseEditor}
      maskClosable={false}
      width={isMobile ? 'calc(100vw - 32px)' : '85%'}
      centered
      style={isMobile ? { maxWidth: 'calc(100vw - 32px)', margin: '0 auto', padding: '0 16px' } : undefined}
      styles={{
        body: {
          maxHeight: isMobile ? 'calc(100dvh - 200px)' : 'calc(100dvh - 110px)',
          overflowY: 'auto',
          padding: isMobile ? '16px 12px' : '8px',
        },
      }}
      footer={null}
    >
      <Suspense
        fallback={(
          <WorkflowEntryFallback
            eyebrow="Editor Workspace"
            title="正在接管章节正文编辑工作区"
            message="系统正在恢复正文编辑、续写入口、分析链路和局部重写工具条，原有编辑状态与提交逻辑保持不变。"
            tags={[
              { label: '章节编辑', color: 'blue' },
              { label: '工作区恢复中', color: 'processing' },
              { label: '提交逻辑保持原样', color: 'green' },
            ]}
          />
        )}
      >
        <LazyChapterEditorModalContent
          contentProps={content}
        />
      </Suspense>
    </Modal>
  );
}
