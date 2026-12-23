import { Suspense, lazy, memo } from 'react';
import type { ChapterBasicModalProps } from './ChapterBasicModal';
import WorkflowEntryFallback from '../../../components/WorkflowEntryFallback';

const LazyChapterBasicModal = lazy(() => import('./ChapterBasicModal'));

function ChapterBasicModalEntry(props: ChapterBasicModalProps) {
  if (!props.open) {
    return null;
  }

  return (
    <Suspense
      fallback={(
        <WorkflowEntryFallback
          eyebrow="Chapter Setup"
          title="正在整理章节基础设置面板"
          message="系统正在恢复章节标题、序号与状态设置面板，原有表单与提交逻辑保持不变。"
          tags={[
            { label: '章节创建 / 编辑', color: 'blue' },
            { label: '表单逻辑保持原样', color: 'green' },
          ]}
        />
      )}
    >
      <LazyChapterBasicModal {...props} />
    </Suspense>
  );
}

export default memo(ChapterBasicModalEntry);
