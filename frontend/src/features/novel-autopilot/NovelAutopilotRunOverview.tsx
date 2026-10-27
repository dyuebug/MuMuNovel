import {
  Alert,
  Card,
  Col,
  Descriptions,
  Progress,
  Row,
  Statistic,
  Tag,
  Typography,
} from 'antd';

import {
  formatNovelAutopilotTimestamp,
  NOVEL_AUTOPILOT_EXECUTION_SCOPE_LABELS,
  NOVEL_AUTOPILOT_EXPORT_FORMAT_LABELS,
  NOVEL_AUTOPILOT_HUMAN_GATE_LABELS,
  NOVEL_AUTOPILOT_PHASE_LABELS,
  NOVEL_AUTOPILOT_RUN_STATUS_META,
  NOVEL_AUTOPILOT_STEP_LABELS,
} from './presentation';
import {
  buildNovelAutopilotRunMetricsViewModel,
  describeNovelAutopilotRunError,
} from './runPresentationModel';
import type { NovelAutopilotRun, NovelAutopilotStepRun } from './types';

const { Text } = Typography;

export interface NovelAutopilotRunOverviewProps {
  run: NovelAutopilotRun;
  steps: readonly NovelAutopilotStepRun[];
}

const NovelAutopilotRunSummary = ({ run }: { run: NovelAutopilotRun }) => {
  const statusMeta = NOVEL_AUTOPILOT_RUN_STATUS_META[run.status];
  const errorDescription = run.last_error_code
    ? describeNovelAutopilotRunError(run.last_error_code)
    : null;

  return (
    <Card size="small" title="当前运行状态">
      <Descriptions size="small" column={{ xs: 1, sm: 2, lg: 3 }}>
        <Descriptions.Item label="状态">
          <Tag color={statusMeta.color}>{statusMeta.label}</Tag>
        </Descriptions.Item>
        <Descriptions.Item label="阶段">
          {NOVEL_AUTOPILOT_PHASE_LABELS[run.current_phase]}
        </Descriptions.Item>
        <Descriptions.Item label="当前步骤">
          {run.current_step ? NOVEL_AUTOPILOT_STEP_LABELS[run.current_step] : '—'}
        </Descriptions.Item>
        <Descriptions.Item label="当前章节">
          {run.current_chapter_number ? `第 ${run.current_chapter_number} 章` : '—'}
        </Descriptions.Item>
        <Descriptions.Item label="执行范围">
          {NOVEL_AUTOPILOT_EXECUTION_SCOPE_LABELS[run.execution_scope]}
        </Descriptions.Item>
        <Descriptions.Item label="人工门">
          {NOVEL_AUTOPILOT_HUMAN_GATE_LABELS[run.human_gate_mode]}
        </Descriptions.Item>
        <Descriptions.Item label="导出格式">
          {run.export_format ? NOVEL_AUTOPILOT_EXPORT_FORMAT_LABELS[run.export_format] : '—'}
        </Descriptions.Item>
        <Descriptions.Item label="创建时间">
          {formatNovelAutopilotTimestamp(run.created_at)}
        </Descriptions.Item>
        <Descriptions.Item label="更新时间">
          {formatNovelAutopilotTimestamp(run.updated_at)}
        </Descriptions.Item>
        {run.next_attempt_at ? (
          <Descriptions.Item label="预计重试时间">
            <Text type="warning">{formatNovelAutopilotTimestamp(run.next_attempt_at)}</Text>
          </Descriptions.Item>
        ) : null}
        <Descriptions.Item label="活动后台任务">
          {run.active_background_task_id ?? '—'}
        </Descriptions.Item>
      </Descriptions>
      {errorDescription ? (
        <Alert
          style={{ marginTop: 12 }}
          type="error"
          showIcon
          message="运行已记录错误"
          description={errorDescription}
        />
      ) : null}
    </Card>
  );
};

const NovelAutopilotRunMetrics = ({
  run,
  steps,
}: NovelAutopilotRunOverviewProps) => {
  const metrics = buildNovelAutopilotRunMetricsViewModel(run, steps);

  return (
    <Card size="small" title="运行指标" styles={{ body: { padding: 12 } }}>
      <Row gutter={[12, 12]}>
        <Col xs={12} md={6}>
          <Statistic
            title="章节进度"
            value={metrics.completedChapters}
            suffix={`/ ${metrics.totalChapters}`}
          />
        </Col>
        <Col xs={12} md={6}>
          <Statistic title="累计字数" value={metrics.totalWordCount} />
        </Col>
        <Col xs={12} md={6}>
          <Statistic
            title="已观察输出 Token（估算）"
            value={metrics.usedTokens}
            suffix={`/ ${metrics.tokenLimit}`}
          />
        </Col>
        <Col xs={12} md={6}>
          <Statistic
            title="成本预算（需 Provider 计价）"
            value={metrics.estimatedCost}
            prefix={metrics.estimatedCost === '—' ? undefined : '$'}
            suffix={`/ ${metrics.costLimit}`}
          />
        </Col>
      </Row>
      <Progress
        percent={metrics.chapterProgress}
        status={run.status === 'failed' ? 'exception' : undefined}
      />
      <Row gutter={[12, 8]} style={{ marginTop: 8 }}>
        <Col xs={24} md={8}>
          <Text type="secondary">运行时间：{metrics.runtime}</Text>
        </Col>
        <Col xs={12} md={8}>
          <Text type={metrics.hasFailedChapters ? 'danger' : 'secondary'}>
            失败章节：{metrics.failedChapterCount}
          </Text>
        </Col>
        <Col xs={12} md={8}>
          <Text type={metrics.hasPendingRewrites ? 'warning' : 'secondary'}>
            待返修：{metrics.pendingRewriteCount}
          </Text>
        </Col>
        <Col xs={12} md={8}>
          <Text type={metrics.hasProviderFailures ? 'danger' : 'secondary'}>
            Provider 连续失败：{metrics.providerFailures} / {metrics.providerFailureLimit}
          </Text>
        </Col>
        <Col xs={12} md={8}>
          <Text type={metrics.hasQualityFailures ? 'warning' : 'secondary'}>
            质量连续失败：{metrics.qualityFailures} / {metrics.qualityFailureLimit}
          </Text>
        </Col>
        <Col xs={12} md={8}>
          <Text type="secondary">
            当前 Step 尝试：{metrics.activeStepAttempt} / {metrics.stepAttemptLimit}
          </Text>
        </Col>
        <Col xs={12} md={8}>
          <Text type="secondary">Run 版本：{metrics.version} / Epoch {metrics.epoch}</Text>
        </Col>
      </Row>
    </Card>
  );
};

export const NovelAutopilotRunOverview = ({
  run,
  steps,
}: NovelAutopilotRunOverviewProps) => (
  <>
    <NovelAutopilotRunSummary run={run} />
    <NovelAutopilotRunMetrics run={run} steps={steps} />
  </>
);
