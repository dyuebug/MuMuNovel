import { theme } from 'antd';
import { alphaColor } from '../theme/alphaColor';

type GuideStepsProps = {
  items: readonly string[];
  tone?: 'primary' | 'neutral' | 'secondary';
  lineHeight?: number;
};

export default function GuideSteps({ items, tone = 'primary', lineHeight }: GuideStepsProps) {
  const { token } = theme.useToken();
  const primary = tone === 'primary';
  const border = primary ? alphaColor(token.colorPrimary, 0.12) : token.colorBorderSecondary;
  return items.map((item, index) => (
    <span
      key={item}
      style={{
        display: 'inline-flex', alignItems: 'center', gap: 8, padding: '6px 12px',
        borderRadius: 999, background: token.colorBgContainer, border: `1px solid ${border}`,
        color: tone === 'secondary' ? token.colorTextSecondary : token.colorText, fontSize: 12, lineHeight,
      }}
    >
      <span style={{ color: token.colorPrimary, fontWeight: 700 }}>{index + 1}</span>
      {item}
    </span>
  ));
}
