import { Col, Typography } from 'antd';
import type { ReactNode } from 'react';

type SummaryItem = {
  label: string;
  value: ReactNode;
  accent: string;
  compact?: boolean;
};

export default function SummaryColumns({ items, wrap }: { items: readonly SummaryItem[]; wrap?: boolean }) {
  return items.map(item => (
    <Col xs={12} key={item.label}>
      <div style={{
        minHeight: 92, borderRadius: 18, padding: '12px 14px',
        background: 'rgba(255,255,255,0.08)', border: '1px solid rgba(255,255,255,0.1)',
        backdropFilter: 'blur(10px)', display: 'flex', flexDirection: 'column', justifyContent: 'space-between',
      }}>
        <Typography.Text style={{ color: 'rgba(255,255,255,0.72)', fontSize: 12, display: 'block' }}>
          {item.label}
        </Typography.Text>
        <Typography.Text style={{
          color: item.accent, fontWeight: 700, fontSize: item.compact ? 15 : 24,
          lineHeight: wrap ? 1.2 : undefined, wordBreak: wrap ? 'break-word' : undefined,
        }}>
          {item.value}
        </Typography.Text>
      </div>
    </Col>
  ));
}
