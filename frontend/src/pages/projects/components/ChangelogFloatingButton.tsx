import { Suspense, lazy, useState } from 'react';
import { Button, Tooltip } from 'antd';
import { FileTextOutlined } from '@ant-design/icons';
import WorkflowEntryFallback from '../../../components/WorkflowEntryFallback';
const LazyChangelogModal = lazy(() => import('./ChangelogModal'));

export default function ChangelogButton() {
  const [showChangelog, setShowChangelog] = useState(false);

  return (
    <>
      <Tooltip title="更新日志">
        <Button
          type="text"
          aria-label="更新日志"
          icon={<FileTextOutlined />}
          style={{ color: 'inherit', width: 40, padding: 0 }}
          onClick={() => setShowChangelog(true)}
        />
      </Tooltip>

      {showChangelog ? (
        <Suspense
          fallback={(
            <WorkflowEntryFallback
              eyebrow="Release Notes"
              title="正在展开更新日志窗口"
              message="系统正在整理版本记录、重点变更与阅读面板，原有打开与关闭逻辑保持不变。"
              tags={[
                { label: '更新日志', color: 'blue' },
                { label: '说明面板恢复中', color: 'processing' },
                { label: '交互逻辑保持原样', color: 'green' },
              ]}
            />
          )}
        >
          <LazyChangelogModal
            visible={showChangelog}
            onClose={() => setShowChangelog(false)}
          />
        </Suspense>
      ) : null}
    </>
  );
}
