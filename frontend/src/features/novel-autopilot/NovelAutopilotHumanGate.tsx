import {
  Alert,
  Button,
  Card,
  Input,
  Popconfirm,
  Space,
  message,
} from 'antd';
import {
  CaretRightOutlined,
  CheckCircleOutlined,
  ReloadOutlined,
  StopOutlined,
} from '@ant-design/icons';
import { useMemo, useState } from 'react';

import { buildNovelAutopilotHumanGateViewModel } from './humanGateModel';
import type {
  NovelAutopilotHumanDecision,
  NovelAutopilotRun,
  NovelAutopilotStepRun,
} from './types';

const consumeHandledAction = (action: Promise<unknown>) => {
  void action.catch(() => undefined);
};

interface NovelAutopilotHumanGateProps {
  run: NovelAutopilotRun;
  steps: NovelAutopilotStepRun[];
  loading: boolean;
  onDecision: (decision: NovelAutopilotHumanDecision, guidance?: string) => Promise<void>;
  onGuidance: (guidance: string) => Promise<void>;
}

export const NovelAutopilotHumanGate = ({
  run,
  steps,
  loading,
  onDecision,
  onGuidance,
}: NovelAutopilotHumanGateProps) => {
  const [guidance, setGuidance] = useState('');
  const viewModel = useMemo(() => buildNovelAutopilotHumanGateViewModel({
    runStatus: run.status,
    lastErrorCode: run.last_error_code,
    steps,
  }), [run.last_error_code, run.status, steps]);

  if (!viewModel) {
    return null;
  }

  const submitGuidance = async () => {
    if (!guidance.trim()) {
      message.warning('请输入后续创作指导');
      return;
    }
    await onGuidance(guidance.trim());
    setGuidance('');
  };
  const hasAction = (action: NovelAutopilotHumanDecision | 'save_guidance') => (
    viewModel.actions.includes(action)
  );

  return (
    <Card size="small" title={viewModel.title}>
      <Alert
        type={viewModel.mode === 'waiting_human' ? 'warning' : 'info'}
        showIcon
        message={viewModel.message}
        description="指导文本只应进入受控生成输入，不应出现在公开 Run、日志或审计结果中。"
        style={{ marginBottom: 12 }}
      />
      <Input.TextArea
        value={guidance}
        onChange={(event) => setGuidance(event.target.value)}
        maxLength={4_000}
        showCount
        autoSize={{ minRows: 3, maxRows: 8 }}
        placeholder="例如：后续三章降低战斗密度，加强人物关系推进，并保持既有世界观约束。"
      />
      <Space wrap style={{ marginTop: 12 }}>
        {hasAction('save_guidance') ? (
          <Button loading={loading} onClick={() => consumeHandledAction(submitGuidance())}>
            保存后续指导
          </Button>
        ) : null}
        {hasAction('accept') ? (
          <Button
            type="primary"
            icon={<CheckCircleOutlined />}
            loading={loading}
            onClick={() => consumeHandledAction(onDecision('accept', guidance))}
          >
            接受并继续
          </Button>
        ) : null}
        {hasAction('retry') ? (
          <Button
            icon={<ReloadOutlined />}
            loading={loading}
            onClick={() => consumeHandledAction(onDecision('retry', guidance))}
          >
            重试
          </Button>
        ) : null}
        {hasAction('repair') ? (
          <Button
            icon={<CaretRightOutlined />}
            loading={loading}
            onClick={() => consumeHandledAction(onDecision('repair', guidance))}
          >
            返修
          </Button>
        ) : null}
        {hasAction('stop') ? (
          <Popconfirm
            title="停止后将把当前 Run 标记为已取消，确定继续？"
            onConfirm={() => consumeHandledAction(onDecision('stop', guidance))}
          >
            <Button danger icon={<StopOutlined />} loading={loading}>停止</Button>
          </Popconfirm>
        ) : null}
      </Space>
    </Card>
  );
};
