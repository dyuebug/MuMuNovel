import { Alert, Card, Descriptions, Tag, Typography } from 'antd';

import { parseProjectExportDescriptor } from './exportDescriptorModel';

const { Text } = Typography;

export interface NovelAutopilotExportSummaryProps {
  projectId: string;
  finalExportRef: string | null;
}

export const NovelAutopilotExportSummary = ({
  projectId,
  finalExportRef,
}: NovelAutopilotExportSummaryProps) => {
  if (!finalExportRef) {
    return null;
  }

  const result = parseProjectExportDescriptor(finalExportRef, projectId);
  const descriptor = result.status === 'valid' ? result.descriptor : null;

  return (
    <Card
      size="small"
      title="最终导出产物"
      extra={(
        <Tag color={descriptor ? 'success' : 'warning'}>
          {descriptor ? '已校验描述符' : '无法解析描述符'}
        </Tag>
      )}
    >
      {descriptor ? (
        <Descriptions size="small" column={{ xs: 1, md: 2 }}>
          <Descriptions.Item label="文件名">{descriptor.filename}</Descriptions.Item>
          <Descriptions.Item label="格式">{descriptor.format.toUpperCase()}</Descriptions.Item>
          <Descriptions.Item label="章节数">{descriptor.chapter_count}</Descriptions.Item>
          <Descriptions.Item label="总字数">
            {new Intl.NumberFormat('zh-CN').format(descriptor.total_word_count)}
          </Descriptions.Item>
          <Descriptions.Item label="内容摘要" span={2}>
            <Text code copyable>{descriptor.content_digest}</Text>
          </Descriptions.Item>
        </Descriptions>
      ) : (
        <Alert
          type="warning"
          showIcon
          message="后端返回了导出引用，但其结构、项目归属或字段值不符合 project-export-artifact/v1 合同。"
        />
      )}
    </Card>
  );
};
