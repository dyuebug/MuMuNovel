import { DownloadOutlined, RobotOutlined } from '@ant-design/icons';
import {
  Alert,
  Button,
  Col,
  Collapse,
  Divider,
  Form,
  InputNumber,
  Row,
  Select,
  Space,
  Switch,
  Tag,
  Typography,
} from 'antd';

import {
  buildNovelAutopilotCreateRunRequest,
  NOVEL_AUTOPILOT_CREATE_RUN_DEFAULTS,
  type NovelAutopilotCreateRunFormValues,
} from './createRunModel';
import {
  NOVEL_AUTOPILOT_EXECUTION_SCOPE_LABELS,
  NOVEL_AUTOPILOT_HUMAN_GATE_LABELS,
} from './presentation';
import type {
  CreateNovelAutopilotRunRequest,
  NovelAutopilotCreateHumanGateMode,
} from './types';

const { Text } = Typography;

const CREATE_HUMAN_GATE_MODES: readonly NovelAutopilotCreateHumanGateMode[] = [
  'fully_automatic',
  'high_risk_only',
  'every_n_chapters',
  'every_chapter',
];

export interface NovelAutopilotCreateRunPanelProps {
  disabled: boolean;
  loading: boolean;
  onCreate: (request: CreateNovelAutopilotRunRequest) => Promise<void>;
}

export const NovelAutopilotCreateRunPanel = ({
  disabled,
  loading,
  onCreate,
}: NovelAutopilotCreateRunPanelProps) => {
  const [form] = Form.useForm<NovelAutopilotCreateRunFormValues>();
  const executionScope = Form.useWatch('execution_scope', form);
  const humanGateMode = Form.useWatch('human_gate_mode', form);

  return (
    <Collapse
      defaultActiveKey={disabled ? [] : ['create']}
      items={[{
        key: 'create',
        label: '启动新的完整成书 Run',
        children: (
          <Form<NovelAutopilotCreateRunFormValues>
            form={form}
            layout="vertical"
            initialValues={NOVEL_AUTOPILOT_CREATE_RUN_DEFAULTS}
            disabled={disabled || loading}
            onFinish={(values) => {
              void onCreate(buildNovelAutopilotCreateRunRequest(values)).catch(() => undefined);
            }}
          >
            {disabled ? (
              <Alert
                type="info"
                showIcon
                style={{ marginBottom: 16 }}
                message="项目已有活动 Run"
                description="创建接口会幂等返回现有 Run。请先完成或取消当前 Run，再启动新配置。"
              />
            ) : null}
            <Alert
              type="info"
              showIcon
              style={{ marginBottom: 16 }}
              message="当前只生成缺失章节"
              description="自动创作会保留已有正文，仅补齐尚未生成的章节；当前不支持覆盖或重新生成既有章节，最终导出格式固定为 TXT。"
            />
            <Row gutter={16}>
              <Col xs={24} md={8}>
                <Form.Item name="execution_scope" label="执行范围" rules={[{ required: true }]}>
                  <Select
                    options={Object.entries(NOVEL_AUTOPILOT_EXECUTION_SCOPE_LABELS)
                      .map(([value, label]) => ({ value, label }))}
                  />
                </Form.Item>
              </Col>
              <Col xs={24} md={8}>
                <Form.Item name="total_chapters" label="目标总章节数" rules={[{ required: true, type: 'number', min: 1 }]}>
                  <InputNumber min={1} max={10_000} style={{ width: '100%' }} />
                </Form.Item>
              </Col>
              <Col xs={24} md={8}>
                <Form.Item name="human_gate_mode" label="人工门策略" rules={[{ required: true }]}>
                  <Select
                    options={CREATE_HUMAN_GATE_MODES.map((value) => ({
                      value,
                      label: NOVEL_AUTOPILOT_HUMAN_GATE_LABELS[value],
                    }))}
                  />
                </Form.Item>
              </Col>
            </Row>
            <Row gutter={16}>
              {executionScope === 'next_n_chapters' ? (
                <Col xs={24} md={8}>
                  <Form.Item name="next_chapter_count" label="接下来生成章节数" rules={[{ required: true, type: 'number', min: 1 }]}>
                    <InputNumber min={1} style={{ width: '100%' }} />
                  </Form.Item>
                </Col>
              ) : null}
              {humanGateMode === 'every_n_chapters' ? (
                <Col xs={24} md={8}>
                  <Form.Item name="gate_interval" label="人工门间隔章节" rules={[{ required: true, type: 'number', min: 1 }]}>
                    <InputNumber min={1} style={{ width: '100%' }} />
                  </Form.Item>
                </Col>
              ) : null}
              <Col xs={24} md={8}>
                <Form.Item name="max_chapters" label="最大章节预算" rules={[{ required: true, type: 'number', min: 1 }]}>
                  <InputNumber min={1} max={10_000} style={{ width: '100%' }} />
                </Form.Item>
              </Col>
              <Col xs={24} md={8}>
                <Form.Item name="max_tokens" label="最大估算输出 Token 预算" rules={[{ required: true, type: 'number', min: 1 }]}>
                  <InputNumber min={1} step={100_000} style={{ width: '100%' }} />
                </Form.Item>
              </Col>
            </Row>
            <Row gutter={16}>
              <Col xs={24} md={8}>
                <Form.Item
                  name="max_estimated_cost"
                  label="最大预估成本（USD，可留空）"
                  extra="当前版本没有统一 Provider 计价来源；填写后会安全地进入人工门，不会使用伪造价格继续运行。"
                  rules={[{ type: 'number', min: 0.0001 }]}
                >
                  <InputNumber min={0.0001} precision={4} style={{ width: '100%' }} />
                </Form.Item>
              </Col>
              <Col xs={24} md={8}>
                <Form.Item name="max_runtime_seconds" label="最大运行秒数" rules={[{ required: true, type: 'number', min: 1 }]}>
                  <InputNumber min={1} step={3600} style={{ width: '100%' }} />
                </Form.Item>
              </Col>
              <Col xs={8} md={4}>
                <Form.Item name="max_step_attempts" label="单步尝试" rules={[{ required: true, type: 'number', min: 1 }]}>
                  <InputNumber min={1} style={{ width: '100%' }} />
                </Form.Item>
              </Col>
              <Col xs={8} md={4}>
                <Form.Item name="max_consecutive_provider_failures" label="Provider 失败" rules={[{ required: true, type: 'number', min: 1 }]}>
                  <InputNumber min={1} style={{ width: '100%' }} />
                </Form.Item>
              </Col>
              <Col xs={8} md={4}>
                <Form.Item name="max_consecutive_quality_failures" label="质量失败" rules={[{ required: true, type: 'number', min: 1 }]}>
                  <InputNumber min={1} style={{ width: '100%' }} />
                </Form.Item>
              </Col>
            </Row>
            <Space size="large" wrap>
              <Form.Item name="run_book_review" valuePropName="checked" noStyle><Switch /> </Form.Item>
              <Text>执行全书审查</Text>
              <Form.Item name="run_book_polish" valuePropName="checked" noStyle><Switch /> </Form.Item>
              <Text>执行全书润色</Text>
              <Tag icon={<DownloadOutlined />} color="blue">导出格式：TXT</Tag>
            </Space>
            <Divider />
            <Button
              type="primary"
              htmlType="submit"
              icon={<RobotOutlined />}
              loading={loading}
              disabled={disabled}
            >
              启动自动创作
            </Button>
          </Form>
        ),
      }]}
    />
  );
};
