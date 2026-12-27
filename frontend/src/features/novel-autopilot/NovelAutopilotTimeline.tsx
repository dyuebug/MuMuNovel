import { Card, Table, Tag, Tooltip, Typography } from 'antd';
import type { TableProps } from 'antd';
import { memo, useMemo } from 'react';

import {
  formatNovelAutopilotTimestamp,
  NOVEL_AUTOPILOT_STEP_LABELS,
} from './presentation';
import {
  buildNovelAutopilotTimelineRows,
  type NovelAutopilotTimelineRow,
} from './timelineModel';
import type {
  NovelAutopilotHumanDecision,
  NovelAutopilotHumanDecisionEvent,
  NovelAutopilotQualityDecision,
  NovelAutopilotStepRun,
  NovelAutopilotStepStatus,
} from './types';

const { Text } = Typography;

const STEP_STATUS_META: Record<NovelAutopilotStepStatus, { label: string; color: string }> = {
  queued: { label: '排队中', color: 'default' },
  running: { label: '运行中', color: 'processing' },
  completed: { label: '完成', color: 'success' },
  skipped: { label: '跳过', color: 'default' },
  failed: { label: '失败', color: 'error' },
  cancelled: { label: '取消', color: 'default' },
  stale: { label: '过期', color: 'warning' },
};

const QUALITY_DECISION_META: Record<NovelAutopilotQualityDecision, { label: string; color: string }> = {
  accept: { label: '通过', color: 'success' },
  auto_repair: { label: '自动修复', color: 'warning' },
  retry: { label: '重试', color: 'processing' },
  manual_review: { label: '人工复核', color: 'gold' },
  reject: { label: '拒绝', color: 'error' },
};

const HUMAN_DECISION_META: Record<NovelAutopilotHumanDecision, { label: string; color: string }> = {
  accept: { label: '接受候选', color: 'success' },
  retry: { label: '重试', color: 'processing' },
  repair: { label: '返修', color: 'warning' },
  stop: { label: '停止', color: 'default' },
};

const resolveHumanDecisionMeta = (decision: string) => (
  HUMAN_DECISION_META[decision as NovelAutopilotHumanDecision]
  ?? { label: `未知决定（${decision || '空值'}）`, color: 'default' }
);

const TIMELINE_COLUMNS: TableProps<NovelAutopilotTimelineRow>['columns'] = [
  {
    title: '事件',
    key: 'event',
    // 事件列吸收剩余宽度，避免宽屏按比例拉伸次数、状态和时间列。
    render: (_, row) => {
      if (row.kind === 'human_decision') {
        const label = <Text strong>人工决定</Text>;
        return row.sourceStep ? (
          <Tooltip title={`关联步骤：${row.sourceStep.step_key}`}>{label}</Tooltip>
        ) : label;
      }
      const step = row.step;
      const isChapterScoped = step.chapter_number !== null;
      const stepLabel = (
        <Text strong style={{ display: 'block', cursor: isChapterScoped ? 'help' : undefined }}>
          {NOVEL_AUTOPILOT_STEP_LABELS[step.step_type]}
        </Text>
      );
      return (
        <div style={{ minWidth: 0 }}>
          {isChapterScoped ? <Tooltip title={step.step_key}>{stepLabel}</Tooltip> : stepLabel}
          {!isChapterScoped ? (
            <Text
              type="secondary"
              ellipsis={{ tooltip: step.step_key }}
              style={{ display: 'block', fontSize: 12 }}
            >
              {step.step_key}
            </Text>
          ) : null}
        </div>
      );
    },
  },
  {
    title: '章节',
    key: 'chapter_number',
    width: 72,
    align: 'center',
    render: (_, row) => {
      const value = row.kind === 'step' ? row.step.chapter_number : row.sourceStep?.chapter_number;
      return <Text style={{ whiteSpace: 'nowrap' }}>{value ? `第${value}章` : '—'}</Text>;
    },
  },
  {
    title: '关联尝试',
    key: 'attempt',
    width: 64,
    align: 'center',
    render: (_, row) => {
      const value = row.kind === 'step' ? row.step.attempt : row.sourceStep?.attempt;
      return <Text style={{ whiteSpace: 'nowrap' }}>{value ? `${value}次` : '—'}</Text>;
    },
  },
  {
    title: '状态',
    key: 'status',
    width: 92,
    align: 'center',
    render: (_, row) => {
      if (row.kind === 'human_decision') {
        return <Tag color="success" style={{ marginInlineEnd: 0, whiteSpace: 'nowrap' }}>已提交</Tag>;
      }
      const meta = STEP_STATUS_META[row.step.status];
      return <Tag color={meta.color} style={{ marginInlineEnd: 0, whiteSpace: 'nowrap' }}>{meta.label}</Tag>;
    },
  },
  {
    title: '决定 / 动作',
    key: 'decision',
    width: 112,
    align: 'center',
    render: (_, row) => {
      if (row.kind === 'human_decision') {
        const meta = resolveHumanDecisionMeta(row.decision.decision);
        return <Tag color={meta.color} style={{ marginInlineEnd: 0, whiteSpace: 'nowrap' }}>{meta.label}</Tag>;
      }
      const value = row.step.quality_decision;
      if (!value) {
        return '—';
      }
      const meta = QUALITY_DECISION_META[value];
      return <Tag color={meta.color} style={{ marginInlineEnd: 0, whiteSpace: 'nowrap' }}>{meta.label}</Tag>;
    },
  },
  {
    title: '错误代码',
    key: 'error_code',
    width: 140,
    align: 'left',
    render: (_, row) => {
      const value = row.kind === 'step' ? row.step.error_code : null;
      return (
        <Text
          type={value ? 'danger' : 'secondary'}
          ellipsis={value ? { tooltip: value } : false}
          style={{ display: 'block', width: '100%', whiteSpace: 'nowrap' }}
        >
          {value ?? '—'}
        </Text>
      );
    },
  },
  {
    title: '事件时间',
    key: 'occurred_at',
    width: 156,
    render: (_, row) => (
      <Text style={{ fontSize: 12, whiteSpace: 'nowrap' }}>
        {formatNovelAutopilotTimestamp(row.occurredAt)}
      </Text>
    ),
  },
];

interface NovelAutopilotTimelineProps {
  steps: NovelAutopilotStepRun[];
  humanDecisions: NovelAutopilotHumanDecisionEvent[];
}

export const NovelAutopilotTimeline = memo(({
  steps,
  humanDecisions,
}: NovelAutopilotTimelineProps) => {
  const rows = useMemo(
    () => buildNovelAutopilotTimelineRows(steps, humanDecisions),
    [humanDecisions, steps],
  );

  return (
    <Card size="small" title={`运行时间线（${rows.length}）`}>
      <Table
        rowKey="id"
        size="small"
        columns={TIMELINE_COLUMNS}
        dataSource={rows}
        pagination={{ pageSize: 10, hideOnSinglePage: true }}
        scroll={{ x: 856 }}
        tableLayout="fixed"
      />
    </Card>
  );
});

NovelAutopilotTimeline.displayName = 'NovelAutopilotTimeline';
