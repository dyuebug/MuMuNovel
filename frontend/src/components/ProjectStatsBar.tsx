type ProjectStatsItem = {
  label: string;
  value: number | null;
  unit: string;
};

export default function ProjectStatsBar({ projectStats }: {
  projectStats: ProjectStatsItem[];
}) {
  return (
    <dl style={{ display: 'flex', margin: 0, flexShrink: 0, textAlign: 'center', lineHeight: 1.4 }}>
      {projectStats.map(({ label, value, unit }, index) => (
        <div
          key={label}
          style={{
            paddingInline: 'clamp(8px, 1.3vw, 22px)',
            borderInlineStart: index ? '1px solid rgba(247, 241, 232, 0.18)' : undefined,
          }}
        >
          <dt style={{ color: 'rgba(247, 241, 232, 0.76)', fontSize: 12 }}>{label}</dt>
          <dd style={{ margin: 0, fontWeight: 600, fontSize: 14, fontVariantNumeric: 'tabular-nums' }}>
            {value === null ? '未设置' : value > 10000 ? `${(value / 10000).toFixed(1)}万` : value}
            {value !== null && <span style={{ fontSize: 12, marginInlineStart: 2 }}>{unit}</span>}
          </dd>
        </div>
      ))}
    </dl>
  );
}
