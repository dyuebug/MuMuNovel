import { Card, Spin, theme } from 'antd';

export interface InlineDeferredPanelProps {
  title: string;
  message?: string;
  eyebrow?: string;
  minHeight?: number | string;
  tags?: Array<{ label: string; color?: string }>;
}

export default function InlineDeferredPanel({
  title,
  minHeight = 96,
}: InlineDeferredPanelProps) {
  const { token } = theme.useToken();

  return (
    <Card
      role="status"
      bordered={false}
      style={{
        minHeight,
        borderRadius: 12,
        background: token.colorBgContainer,
        border: `1px solid ${token.colorBorderSecondary}`,
      }}
      styles={{ body: { padding: 16, height: '100%' } }}
    >
      <div style={{ display: 'flex', alignItems: 'center', gap: 12, minHeight: 40 }}>
        <Spin size="small" />
        <span style={{ color: token.colorTextSecondary, fontSize: 14 }}>{title || '正在加载…'}</span>
      </div>
    </Card>
  );
}
