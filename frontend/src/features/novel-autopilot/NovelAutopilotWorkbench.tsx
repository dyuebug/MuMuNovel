import {
  Alert,
  Button,
  Card,
  Col,
  Empty,
  Popconfirm,
  Row,
  Space,
  Spin,
  Switch,
  Typography,
  message,
  theme,
} from 'antd';
import {
  CloseCircleOutlined,
  PauseCircleOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { useMemo, useState } from 'react';

import { ModelOutputSections, type ModelOutputTaskStatus } from '../../components/ModelOutputPanel';
import { useBackgroundTaskOutputStream } from '../../hooks/useBackgroundTaskOutputStream';
import { NovelAutopilotCreateRunPanel } from './NovelAutopilotCreateRunPanel';
import { NovelAutopilotExportSummary } from './NovelAutopilotExportSummary';
import { NovelAutopilotHumanGate } from './NovelAutopilotHumanGate';
import { NovelAutopilotRunOverview } from './NovelAutopilotRunOverview';
import { NovelAutopilotTimeline } from './NovelAutopilotTimeline';
import { useNovelAutopilotWorkbench } from './useNovelAutopilotWorkbench';
import type {
  CreateNovelAutopilotRunRequest,
  NovelAutopilotRunStatus,
} from './types';
import { isNovelAutopilotRunTerminal } from './types';

const { Paragraph, Text, Title } = Typography;

const SHOW_RUNTIME_STATUS_KEY = 'mumu-novel-autopilot-show-runtime-status';
const SHOW_REASONING_KEY = 'mumu-novel-autopilot-show-provider-reasoning';
const SHOW_GENERATED_CONTENT_KEY = 'mumu-novel-autopilot-show-generated-content';

interface NovelAutopilotWorkbenchProps {
  projectId: string;
}

const consumeHandledAction = (action: Promise<unknown>) => {
  void action.catch(() => undefined);
};

const readBooleanPreference = (key: string, fallback: boolean) => {
  if (typeof window === 'undefined') {
    return fallback;
  }
  const value = window.localStorage.getItem(key);
  return value === null ? fallback : value === 'true';
};

const writeBooleanPreference = (key: string, value: boolean) => {
  if (typeof window !== 'undefined') {
    window.localStorage.setItem(key, String(value));
  }
};

const toOutputTaskStatus = (status: NovelAutopilotRunStatus): ModelOutputTaskStatus => {
  if (status === 'completed') return 'completed';
  if (status === 'failed') return 'failed';
  if (status === 'cancelled') return 'cancelled';
  return 'running';
};

const PreferenceSwitch = ({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) => (
  <Space size={6}>
    <Text>{label}</Text>
    <Switch aria-label={label} size="small" checked={checked} onChange={onChange} />
  </Space>
);

export const NovelAutopilotWorkbench = ({ projectId }: NovelAutopilotWorkbenchProps) => {
  const { token } = theme.useToken();
  const {
    state,
    refresh,
    createRun,
    pause,
    resume,
    cancel,
    updateGuidance,
    submitDecision,
    dismissError,
  } = useNovelAutopilotWorkbench(projectId);
  const run = state.run;
  const output = useBackgroundTaskOutputStream(run?.active_background_task_id ?? null, Boolean(run?.active_background_task_id));
  const [showRuntimeStatus, setShowRuntimeStatus] = useState(() => readBooleanPreference(SHOW_RUNTIME_STATUS_KEY, true));
  const [showProviderReasoning, setShowProviderReasoning] = useState(() => readBooleanPreference(SHOW_REASONING_KEY, false));
  const [showGeneratedContent, setShowGeneratedContent] = useState(() => readBooleanPreference(SHOW_GENERATED_CONTENT_KEY, true));

  const hasActiveRun = Boolean(run && !isNovelAutopilotRunTerminal(run.status));
  const controls = useMemo(() => {
    if (!run) return null;
    return {
      canPause: run.status === 'running' || run.status === 'queued',
      canResume: run.status === 'paused',
      canCancel: !isNovelAutopilotRunTerminal(run.status),
    };
  }, [run]);

  const updatePreference = (key: string, setter: (value: boolean) => void) => (value: boolean) => {
    setter(value);
    writeBooleanPreference(key, value);
  };

  const handleCreate = async (request: CreateNovelAutopilotRunRequest) => {
    const response = await createRun(request);
    message.success(response.created ? '自动创作 Run 已创建' : '已连接项目中现有的活动 Run');
  };

  const handleAction = async (operation: () => Promise<unknown>, successText: string) => {
    await operation();
    message.success(successText);
  };

  if (state.loading) {
    return <div style={{ minHeight: 280, display: 'grid', placeItems: 'center' }}><Spin size="large" /></div>;
  }

  return (
    <div
      data-testid="novel-autopilot-workbench"
      style={{ minHeight: '100%', display: 'flex', flexDirection: 'column', overflow: 'visible', gap: 16 }}
    >
      <Card
        styles={{ body: { padding: 16 } }}
        style={{ borderColor: token.colorBorderSecondary }}
      >
        <Row gutter={[16, 16]} align="middle" justify="space-between">
          <Col flex="auto">
            <Title level={3} style={{ margin: 0 }}>自动创作工作台</Title>
            <Paragraph type="secondary" style={{ margin: '6px 0 0' }}>
              持久化串联设定、大纲、逐章生成、质量闭环、全书审查、润色与真实导出；每个 Tick 最多推进一个 Step。
            </Paragraph>
          </Col>
          <Col>
            <Space wrap>
              <PreferenceSwitch label="运行状态" checked={showRuntimeStatus} onChange={updatePreference(SHOW_RUNTIME_STATUS_KEY, setShowRuntimeStatus)} />
              <PreferenceSwitch label="Provider 思考" checked={showProviderReasoning} onChange={updatePreference(SHOW_REASONING_KEY, setShowProviderReasoning)} />
              <PreferenceSwitch label="生成内容" checked={showGeneratedContent} onChange={updatePreference(SHOW_GENERATED_CONTENT_KEY, setShowGeneratedContent)} />
              <Button icon={<ReloadOutlined />} loading={state.refreshing} onClick={() => consumeHandledAction(refresh())}>刷新</Button>
            </Space>
          </Col>
        </Row>
      </Card>

      {state.error ? (
        <Alert
          type="error"
          showIcon
          closable
          message="自动创作操作失败"
          description={state.error.message}
          onClose={dismissError}
        />
      ) : null}

      {state.projectDataSyncError ? (
        <Alert
          type="warning"
          showIcon
          message="项目数据同步延迟"
          description={state.projectDataSyncError}
        />
      ) : null}

      {run && showRuntimeStatus ? (
        <div style={{ position: 'sticky', top: 0, zIndex: 5, display: 'grid', gap: 12, background: token.colorBgLayout, paddingBottom: 4 }}>
          <NovelAutopilotRunOverview run={run} steps={state.steps} />
        </div>
      ) : null}

      {run && controls ? (
        <Card size="small" title="运行控制">
          <Space wrap>
            <Button icon={<PauseCircleOutlined />} disabled={!controls.canPause} loading={state.mutating} onClick={() => consumeHandledAction(handleAction(pause, '已请求暂停自动创作'))}>暂停</Button>
            <Button type="primary" icon={<PlayCircleOutlined />} disabled={!controls.canResume} loading={state.mutating} onClick={() => consumeHandledAction(handleAction(resume, '已恢复自动创作'))}>恢复</Button>
            <Popconfirm title="取消后当前 Run 不可恢复，已提交的业务数据不会删除。确定取消？" onConfirm={() => consumeHandledAction(handleAction(cancel, '自动创作已取消'))}>
              <Button danger icon={<CloseCircleOutlined />} disabled={!controls.canCancel} loading={state.mutating}>取消</Button>
            </Popconfirm>
            <Text type="secondary">控制命令使用 expected_version CAS，避免旧页面覆盖新状态。</Text>
          </Space>
        </Card>
      ) : null}

      {run ? (
        <NovelAutopilotHumanGate
          run={run}
          steps={state.steps}
          loading={state.mutating}
          onGuidance={async (guidance) => {
            await updateGuidance(guidance);
            message.success('后续指导已更新');
          }}
          onDecision={async (decision, guidance) => {
            await submitDecision(decision, guidance);
            message.success('人工决定已提交');
          }}
        />
      ) : null}

      {run ? (
        <ModelOutputSections
          reasoningContent={output.reasoningContent}
          generatedContent={output.generatedContent}
          reasoningTruncated={output.reasoningTruncated}
          contentTruncated={output.contentTruncated}
          taskStatus={toOutputTaskStatus(run.status)}
          showReasoning={showProviderReasoning}
          showGeneratedContent={showGeneratedContent}
        />
      ) : null}

      {!run ? (
        <Card><Empty description="当前项目还没有自动创作 Run，请配置后启动。" /></Card>
      ) : null}

      <NovelAutopilotCreateRunPanel
        disabled={hasActiveRun}
        loading={state.mutating}
        onCreate={handleCreate}
      />

      {run ? (
        <NovelAutopilotTimeline steps={state.steps} humanDecisions={state.humanDecisions} />
      ) : null}
      {run ? (
        <NovelAutopilotExportSummary
          projectId={projectId}
          finalExportRef={run.final_export_ref}
        />
      ) : null}
    </div>
  );
};

export default NovelAutopilotWorkbench;
