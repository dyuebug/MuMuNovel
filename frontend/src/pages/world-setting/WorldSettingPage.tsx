import { Card, Descriptions, Empty, Typography, Button, Modal, Form, Input, message, Flex, InputNumber, Select, Alert, theme } from 'antd';
import { GlobalOutlined, EditOutlined, SyncOutlined, FormOutlined } from '@ant-design/icons';
import { useEffect, useRef, useState } from 'react';
import { useStore } from '../../store';
import { useBackgroundTaskStore } from '../../store/backgroundTasks';
import { selectLatestActiveBackgroundTask } from '../../store/backgroundTaskSelectors';
import { trackedBackgroundTaskApi as backgroundTaskApi } from '../../features/background-tasks/trackedClient';
import { projectApi } from '../../services/modules/projects';
import { formatBackgroundTaskError } from '../../utils/taskPolling';
import { useRestorableBackgroundTaskPolling } from '../../hooks/useRestorableBackgroundTaskPolling';
import { useBackgroundTaskOutputStream } from '../../hooks/useBackgroundTaskOutputStream';
import { isRequestCancelledError } from '../../services/core/httpClient';
import { SSELoadingOverlay } from '../../components/SSELoadingOverlay';
import { designDisplayFont } from '../../theme/themeConfig';
import type { QualityPreset } from '../../types';
import {
  createCompletedTaskReplayStorage,
  selectCompletedTaskReplaySignature,
  WORLD_TASK_REPLAY_HANDLED_KEY_PREFIX,
  WORLD_TASK_REPLAY_REQUEST_KEY_PREFIX,
} from '../../features/background-tasks/taskReplay';
import {
  CREATIVE_MODE_OPTIONS,
  PLOT_STAGE_OPTIONS,
  QUALITY_PRESET_OPTIONS,
  STORY_FOCUS_OPTIONS,
  resolveOptionDescription,
  resolveOptionLabel,
} from '../../utils/generationPreferenceOptions';

const { Title, Paragraph } = Typography;
const { TextArea } = Input;
const worldTaskReplayStorage = createCompletedTaskReplayStorage({
  handledKeyPrefix: WORLD_TASK_REPLAY_HANDLED_KEY_PREFIX,
  requestedTaskKeyPrefix: WORLD_TASK_REPLAY_REQUEST_KEY_PREFIX,
});

const selectActiveWorldTask = (
  tasks: Record<string, import('../../store/backgroundTasks').TrackedBackgroundTask>,
  projectId?: string | null,
) => selectLatestActiveBackgroundTask(
  tasks,
  projectId,
  (task) => task.taskType === 'world_regenerate',
);

const selectWorldReplayTaskSignature = (
  tasks: Record<string, import('../../store/backgroundTasks').TrackedBackgroundTask>,
  projectId?: string | null,
): string => selectCompletedTaskReplaySignature({
  tasks,
  projectId,
  storage: worldTaskReplayStorage,
  matchesTask: (task) => task.taskType === 'world_regenerate',
});

export default function WorldSetting() {
  const { token } = theme.useToken();
  const { currentProject, setCurrentProject } = useStore();
  const activeProjectIdRef = useRef<string | null>(currentProject?.id ?? null);
  const [isEditModalVisible, setIsEditModalVisible] = useState(false);
  const [editForm] = Form.useForm();
  const [isSaving, setIsSaving] = useState(false);
  const [isEditProjectModalVisible, setIsEditProjectModalVisible] = useState(false);
  const [editProjectForm] = Form.useForm();
  const [isSavingProject, setIsSavingProject] = useState(false);
  const selectedDefaultQualityPreset = Form.useWatch('default_quality_preset', editProjectForm) as QualityPreset | undefined;
  const selectedDefaultQualityPresetOption = QUALITY_PRESET_OPTIONS.find(
    (item) => item.value === selectedDefaultQualityPreset,
  );
  const [isRegenerating, setIsRegenerating] = useState(false);
  const [outputTaskId, setOutputTaskId] = useState<string | null>(null);
  const modelOutput = useBackgroundTaskOutputStream(outputTaskId);
  const [isCancellingTask, setIsCancellingTask] = useState(false);
  const [regenerateProgress, setRegenerateProgress] = useState(0);
  const [regenerateMessage, setRegenerateMessage] = useState('');
  const [isPreviewModalVisible, setIsPreviewModalVisible] = useState(false);
  const [newWorldData, setNewWorldData] = useState<{
    time_period: string;
    location: string;
    atmosphere: string;
    rules: string;
  } | null>(null);
  const [isSavingPreview, setIsSavingPreview] = useState(false);
  const [modal, contextHolder] = Modal.useModal();
  const activeTrackedWorldTask = useBackgroundTaskStore(
    (state) => selectActiveWorldTask(state.tasks, currentProject?.id)
  );
  const worldReplayTaskSignature = useBackgroundTaskStore(
    (state) => selectWorldReplayTaskSignature(state.tasks, currentProject?.id)
  );

  useEffect(() => {
    activeProjectIdRef.current = currentProject?.id ?? null;
    setOutputTaskId(null);
  }, [currentProject?.id]);

  const { currentTaskIdRef, startTaskPolling, stopTaskPolling } = useRestorableBackgroundTaskPolling({
    projectId: currentProject?.id,
    activeTrackedTask: activeTrackedWorldTask,
    isMatchingTask: (task) => task.task_type === 'world_regenerate' && (task.status === 'pending' || task.status === 'running'),
    onRestoreTask: ({ taskId, progress, message: taskMessage }) => {
      if (!activeProjectIdRef.current) {
        return;
      }
      setOutputTaskId(taskId);
      setIsRegenerating(true);
      setIsCancellingTask(false);
      setRegenerateProgress(progress || 0);
      setRegenerateMessage(taskMessage || '正在恢复世界观重建任务...');
    },
    createPollingOptions: () => ({
      pollTask: (currentPollingTaskId) => backgroundTaskApi.getTaskStatus(currentPollingTaskId),
      onTask: (task) => {
        if (!activeProjectIdRef.current || task.project_id !== activeProjectIdRef.current) {
          return;
        }
        setRegenerateProgress(task.progress || 0);
        setRegenerateMessage(task.message || '');
      },
      onCompleted: (task) => {
        if (!activeProjectIdRef.current || task.project_id !== activeProjectIdRef.current) {
          stopTaskPolling();
          currentTaskIdRef.current = null;
          setOutputTaskId(null);
          return;
        }
        stopTaskPolling();
        currentTaskIdRef.current = null;
        setOutputTaskId(null);
        setIsCancellingTask(false);
        setIsRegenerating(false);
        setRegenerateProgress(0);
        setRegenerateMessage('');

        const result = task.result as Record<string, unknown> | null;
        if (result) {
          worldTaskReplayStorage.markHandled(task.task_id);
          setNewWorldData({
            time_period: String(result.time_period || ''),
            location: String(result.location || ''),
            atmosphere: String(result.atmosphere || ''),
            rules: String(result.rules || ''),
          });
        }
        setIsPreviewModalVisible(true);
      },
      onFailed: (task) => {
        if (!activeProjectIdRef.current || task.project_id !== activeProjectIdRef.current) {
          stopTaskPolling();
          currentTaskIdRef.current = null;
          setOutputTaskId(null);
          return;
        }
        stopTaskPolling();
        currentTaskIdRef.current = null;
        setOutputTaskId(null);
        setIsCancellingTask(false);
        setIsRegenerating(false);
        setRegenerateProgress(0);
        setRegenerateMessage('');
        message.error(formatBackgroundTaskError(task.error, task.message, '世界设定重生失败'));
      },
      onCancelled: (task) => {
        if (!activeProjectIdRef.current || task.project_id !== activeProjectIdRef.current) {
          stopTaskPolling();
          currentTaskIdRef.current = null;
          setOutputTaskId(null);
          return;
        }
        stopTaskPolling();
        currentTaskIdRef.current = null;
        setOutputTaskId(null);
        setIsCancellingTask(false);
        setIsRegenerating(false);
        setRegenerateProgress(0);
        setRegenerateMessage('');
        message.info(task.message || '已取消重生');
      },
      onPollingError: (error) => {
        if (isRequestCancelledError(error)) {
          return;
        }
        console.error('世界设定轮询失败:', error);
        stopTaskPolling();
        currentTaskIdRef.current = null;
        setOutputTaskId(null);
        setIsCancellingTask(false);
        setIsRegenerating(false);
        setRegenerateProgress(0);
        setRegenerateMessage('世界设定重生状态轮询失败，请稍后刷新重试');
        if (currentProject?.id) {
          const targetProjectId = currentProject.id;
          void projectApi.getProject(targetProjectId).then((project) => {
            if (activeProjectIdRef.current === targetProjectId) {
              setCurrentProject(project);
            }
          }).catch(() => undefined);
        }
        message.error('世界设定重生状态轮询失败，请稍后重试');
      },
    }),
  });



  useEffect(() => {
    if (!currentProject?.id || currentTaskIdRef.current || isPreviewModalVisible || newWorldData) {
      return;
    }

    if (!worldReplayTaskSignature) {
      return;
    }

    const [taskId, replayMode] = worldReplayTaskSignature.split(':');
    if (!taskId) {
      return;
    }

    const tasks = useBackgroundTaskStore.getState().tasks;
    const completedTask = tasks[taskId];

    if (!completedTask?.result) {
      return;
    }

    if (completedTask.projectId && completedTask.projectId !== currentProject.id) {
      return;
    }

    if (replayMode === 'requested') {
      worldTaskReplayStorage.clearRequestedTaskId(currentProject.id);
    }
    worldTaskReplayStorage.markHandled(completedTask.taskId);
    setNewWorldData({
      time_period: String(completedTask.result.time_period || ''),
      location: String(completedTask.result.location || ''),
      atmosphere: String(completedTask.result.atmosphere || ''),
      rules: String(completedTask.result.rules || ''),
    });
    setIsPreviewModalVisible(true);
  }, [currentProject?.id, currentTaskIdRef, isPreviewModalVisible, newWorldData, worldReplayTaskSignature]);

  const handleRegenerateBackground = async () => {
    if (!currentProject) return;
    if (isRegenerating || activeTrackedWorldTask) {
      message.info('后台世界观任务正在运行，请稍后查看结果');
      return;
    }

    modal.confirm({
      title: '确认重新生成',
      content: '确定要使用智能重新生成世界观设定吗？这将替换当前的世界观内容。',
      centered: true,
      okText: '确认重新生成',
      cancelText: '取消',
      onOk: async () => {
        setIsRegenerating(true);
        setIsCancellingTask(false);
        setRegenerateProgress(0);
        setRegenerateMessage('正在创建后台任务...');

        try {
          const task = await backgroundTaskApi.createTask({
            task_type: 'world_regenerate',
            project_id: currentProject.id,
            payload: {},
          });
          message.success('后台世界观生成任务已创建，可继续进行其他操作');
          currentTaskIdRef.current = task.task_id;
          setOutputTaskId(task.task_id);
          startTaskPolling(task.task_id);
        } catch (error) {
          console.error('创建后台任务失败:', error);
          currentTaskIdRef.current = null;
          setOutputTaskId(null);
          setIsCancellingTask(false);
          setIsRegenerating(false);
          setRegenerateProgress(0);
          setRegenerateMessage('');
          message.error('重新生成失败，请重试');
        }
      }
    });
  };

  const handleCancelRegenerateTask = async () => {
    const taskId = currentTaskIdRef.current;
    if (!taskId || isCancellingTask) {
      return;
    }

    setIsCancellingTask(true);
    try {
      await backgroundTaskApi.cancelTask(taskId);
      message.info('正在取消后台任务...');
      stopTaskPolling();
      currentTaskIdRef.current = null;
      setOutputTaskId(null);
      setIsRegenerating(false);
      setRegenerateProgress(0);
      setRegenerateMessage('');
    } catch (error) {
      console.error('取消世界观重生成任务失败:', error);
      message.error('取消任务失败，请重试');
    } finally {
      setIsCancellingTask(false);
    }
  };

  // 确认保存重新生成的内容
  const handleConfirmSave = async () => {
    if (!currentProject || !newWorldData) return;

    setIsSavingPreview(true);
    try {
      const updatedProject = await projectApi.updateProject(currentProject.id, {
        world_time_period: newWorldData.time_period,
        world_location: newWorldData.location,
        world_atmosphere: newWorldData.atmosphere,
        world_rules: newWorldData.rules,
      });

      setCurrentProject(updatedProject);
      message.success('世界观已更新！');
      setIsPreviewModalVisible(false);
      setNewWorldData(null);
    } catch (error) {
      console.error('保存失败:', error);
      message.error('保存失败，请重试');
    } finally {
      setIsSavingPreview(false);
    }
  };

  // 取消保存，关闭预览
  const handleCancelSave = () => {
    setIsPreviewModalVisible(false);
    setNewWorldData(null);
    message.info('已取消，保持原有内容');
  };

  if (!currentProject) return null;

  const openWorldEditor = () => {
    editForm.setFieldsValue({
      world_time_period: currentProject.world_time_period || '',
      world_location: currentProject.world_location || '',
      world_atmosphere: currentProject.world_atmosphere || '',
      world_rules: currentProject.world_rules || '',
    });
    setIsEditModalVisible(true);
  };

  const openProjectEditor = () => {
    editProjectForm.setFieldsValue({
      title: currentProject.title || '',
      description: currentProject.description || '',
      theme: currentProject.theme || '',
      genre: currentProject.genre || '',
      narrative_perspective: currentProject.narrative_perspective || '',
      target_words: currentProject.target_words || 0,
      default_creative_mode: currentProject.default_creative_mode,
      default_story_focus: currentProject.default_story_focus,
      default_plot_stage: currentProject.default_plot_stage,
      default_story_creation_brief: currentProject.default_story_creation_brief || '',
      default_quality_preset: currentProject.default_quality_preset,
      default_quality_notes: currentProject.default_quality_notes || '',
    });
    setIsEditProjectModalVisible(true);
  };

  const panelStyle = {
    minWidth: 0,
    padding: 'clamp(14px, 1.4vw, 22px)',
    borderRadius: token.borderRadiusLG,
    border: `1px solid ${token.colorBorderSecondary}`,
    background: token.colorBgContainer,
    overflowWrap: 'anywhere',
  } as const;
  const sectionTitleStyle = { margin: 0, fontFamily: designDisplayFont };
  const worldSections = [
    {
      key: 'time_period',
      title: '时间设定',
      color: token.colorPrimary,
      content: currentProject.world_time_period,
      summary: '定义时代背景、文明阶段与历史感。',
    },
    {
      key: 'location',
      title: '地点设定',
      color: token.colorSuccess,
      content: currentProject.world_location,
      summary: '承载地理空间、区域差异与场景分层。',
    },
    {
      key: 'atmosphere',
      title: '氛围设定',
      color: token.colorWarning,
      content: currentProject.world_atmosphere,
      summary: '决定作品整体情绪、质地和阅读温度。',
    },
    {
      key: 'rules',
      title: '规则设定',
      color: token.colorError,
      content: currentProject.world_rules,
      summary: '约束力量体系、社会规则与冲突边界。',
    },
  ] as const;
  const filledSections = worldSections.filter((section) => section.content);

  const projectSummaryItems = [
    {
      label: '小说类型',
      value: currentProject.genre || '未设定',
    },
    {
      label: '叙事视角',
      value: currentProject.narrative_perspective || '未设定',
    },
    {
      label: '目标字数',
      value: currentProject.target_words ? `${currentProject.target_words.toLocaleString()} 字` : '未设定',
    },
  ];

  const preferenceSummaryItems = [
    {
      label: '默认创作模式',
      value: resolveOptionLabel(CREATIVE_MODE_OPTIONS, currentProject.default_creative_mode),
    },
    {
      label: '结构侧重点',
      value: resolveOptionLabel(STORY_FOCUS_OPTIONS, currentProject.default_story_focus),
    },
    {
      label: '剧情阶段',
      value: resolveOptionLabel(PLOT_STAGE_OPTIONS, currentProject.default_plot_stage),
    },
    {
      label: '质量预设',
      value: resolveOptionLabel(QUALITY_PRESET_OPTIONS, currentProject.default_quality_preset),
    },
  ];
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 14, paddingBottom: 16, color: token.colorText }}>
      {contextHolder}
      <Flex align="center" justify="space-between" wrap gap={12} style={{ padding: '4px 2px' }}>
        <Flex vertical gap={6} style={{ minWidth: 0 }}>
          <Title level={3} style={sectionTitleStyle}>
            <GlobalOutlined style={{ marginRight: 10, color: token.colorPrimary }} />
            世界设定
          </Title>
          <Flex wrap gap="4px 18px" style={{ overflowWrap: 'anywhere' }}>
            {projectSummaryItems.map(({ label, value }) => (
              <span key={label}>
                <Typography.Text type="secondary" style={{ marginRight: 6 }}>{label}</Typography.Text>
                <Typography.Text strong>{value}</Typography.Text>
              </span>
            ))}
          </Flex>
        </Flex>
        <Flex wrap gap={8}>
          <Button
            icon={<SyncOutlined />}
            onClick={handleRegenerateBackground}
            disabled={Boolean(isRegenerating || activeTrackedWorldTask)}
          >
            智能重新生成
          </Button>
          <Button icon={<FormOutlined />} onClick={openProjectEditor}>编辑基础信息</Button>
          <Button type="primary" icon={<EditOutlined />} onClick={openWorldEditor}>编辑世界观</Button>
        </Flex>
      </Flex>

      <Flex wrap gap={14} align="flex-start">
        <section style={{ ...panelStyle, flex: '1.8 1 420px' }}>
          <Title level={4} style={sectionTitleStyle}>小说世界观</Title>
          {filledSections.length === 0 ? (
            <Empty description="暂无世界设定信息" style={{ padding: '24px 0 12px' }}>
              <Paragraph type="secondary" style={{ maxWidth: 420, margin: '8px auto 16px' }}>
                填写故事的时间、地点、氛围和规则，为角色、组织和章节生成提供背景。
              </Paragraph>
              <Button type="primary" icon={<EditOutlined />} onClick={openWorldEditor}>
                立即创建世界观
              </Button>
            </Empty>
          ) : filledSections.map((section) => (
            <section key={section.key} style={{ marginTop: 16, borderTop: `1px solid ${token.colorBorderSecondary}`, paddingTop: 16 }}>
              <Title
                level={5}
                style={{ margin: '0 0 4px', borderInlineStart: `3px solid ${section.color}`, paddingInlineStart: 8 }}
              >
                {section.title}
              </Title>
              <Typography.Text type="secondary" style={{ fontSize: 13 }}>{section.summary}</Typography.Text>
              <Paragraph style={{ margin: '8px 0 0', whiteSpace: 'pre-wrap', lineHeight: 1.85, fontSize: 15 }}>
                {section.content}
              </Paragraph>
            </section>
          ))}
        </section>

        <Flex vertical gap={14} style={{ flex: '1 1 310px', minWidth: 0 }}>
          <section style={panelStyle}>
            <Title level={4} style={sectionTitleStyle}>基础信息</Title>
            <Descriptions
              size="small"
              column={1}
              colon={false}
              style={{ marginTop: 14 }}
              styles={{
                label: { width: 'clamp(84px, 8vw, 112px)', color: token.colorTextSecondary },
                content: { whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' },
              }}
            >
              <Descriptions.Item label="小说名称">{currentProject.title}</Descriptions.Item>
              {currentProject.description && (
                <Descriptions.Item label="小说简介">{currentProject.description}</Descriptions.Item>
              )}
              <Descriptions.Item label="小说主题">{currentProject.theme || '未设定'}</Descriptions.Item>
              <Descriptions.Item label="默认创作总控摘要">
                {currentProject.default_story_creation_brief?.trim() || '未设定'}
              </Descriptions.Item>
              <Descriptions.Item label="默认质量补充偏好">
                {currentProject.default_quality_notes?.trim() || '未设定'}
              </Descriptions.Item>
            </Descriptions>
          </section>

          <Flex vertical gap={12} style={panelStyle}>
            <Title level={4} style={sectionTitleStyle}>创作偏好速览</Title>
            {preferenceSummaryItems.map(({ label, value }) => (
              <Flex key={label} justify="space-between" gap={12}>
                <Typography.Text type="secondary">{label}</Typography.Text>
                <Typography.Text strong style={{ textAlign: 'right' }}>{value}</Typography.Text>
              </Flex>
            ))}
            <Typography.Text type="secondary" style={{ fontSize: 13 }}>
              当前质量预设说明：{resolveOptionDescription(QUALITY_PRESET_OPTIONS, currentProject.default_quality_preset) || '未设置额外质量说明。'}
            </Typography.Text>
          </Flex>
        </Flex>
      </Flex>

      {/* 编辑世界观模态框 */}
      <Modal
        title="编辑世界观"
        open={isEditModalVisible}
        centered
        onCancel={() => {
          setIsEditModalVisible(false);
          editForm.resetFields();
        }}
        onOk={async () => {
          try {
            const values = await editForm.validateFields();
            setIsSaving(true);

            const updatedProject = await projectApi.updateProject(currentProject.id, {
              world_time_period: values.world_time_period,
              world_location: values.world_location,
              world_atmosphere: values.world_atmosphere,
              world_rules: values.world_rules,
            });

            setCurrentProject(updatedProject);
            message.success('世界观更新成功');
            setIsEditModalVisible(false);
            editForm.resetFields();
          } catch (error) {
            console.error('更新世界观失败:', error);
            message.error('更新失败，请重试');
          } finally {
            setIsSaving(false);
          }
        }}
        confirmLoading={isSaving}
        width={800}
        okText="保存"
        cancelText="取消"
      >
        <Alert
          type="info"
          showIcon
          style={{ borderRadius: 14, marginBottom: 16 }}
          message="编辑建议"
          description="建议用“背景 -> 作用 -> 限制”的方式写每一项，这样后续角色和章节生成更容易复用。"
        />
        <Form
          form={editForm}
          layout="vertical"
          style={{ marginTop: 16 }}
        >
          <Form.Item
            label="时间设定"
            name="world_time_period"
            rules={[{ required: true, message: '请输入时间设定' }]}
          >
            <TextArea
              rows={4}
              placeholder="描述故事发生的时代背景..."
              showCount
              maxLength={1000}
            />
          </Form.Item>

          <Form.Item
            label="地点设定"
            name="world_location"
            rules={[{ required: true, message: '请输入地点设定' }]}
          >
            <TextArea
              rows={4}
              placeholder="描述故事发生的地理位置和环境..."
              showCount
              maxLength={1000}
            />
          </Form.Item>

          <Form.Item
            label="氛围设定"
            name="world_atmosphere"
            rules={[{ required: true, message: '请输入氛围设定' }]}
          >
            <TextArea
              rows={4}
              placeholder="描述故事的整体氛围和基调..."
              showCount
              maxLength={1000}
            />
          </Form.Item>

          <Form.Item
            label="规则设定"
            name="world_rules"
            rules={[{ required: true, message: '请输入规则设定' }]}
          >
            <TextArea
              rows={4}
              placeholder="描述这个世界的特殊规则和设定..."
              showCount
              maxLength={1000}
            />
          </Form.Item>
        </Form>
      </Modal>

      {/* 编辑项目基础信息模态框 */}
      <Modal
        title="编辑项目基础信息"
        open={isEditProjectModalVisible}
        centered
        onCancel={() => {
          setIsEditProjectModalVisible(false);
          editProjectForm.resetFields();
        }}
        onOk={async () => {
          try {
            const values = await editProjectForm.validateFields();
            setIsSavingProject(true);

            const updatedProject = await projectApi.updateProject(currentProject.id, {
              title: values.title,
              description: values.description,
              theme: values.theme,
              genre: values.genre,
              narrative_perspective: values.narrative_perspective,
              target_words: values.target_words,
              default_creative_mode: values.default_creative_mode,
              default_story_focus: values.default_story_focus,
              default_plot_stage: values.default_plot_stage,
              default_story_creation_brief: values.default_story_creation_brief,
              default_quality_preset: values.default_quality_preset,
              default_quality_notes: values.default_quality_notes,
            });

            setCurrentProject(updatedProject);
            message.success('项目基础信息更新成功');
            setIsEditProjectModalVisible(false);
            editProjectForm.resetFields();
          } catch (error) {
            console.error('更新项目基础信息失败:', error);
            message.error('更新失败，请重试');
          } finally {
            setIsSavingProject(false);
          }
        }}
        confirmLoading={isSavingProject}
        width={800}
        okText="保存"
        cancelText="取消"
      >
        <Alert
          type="info"
          showIcon
          style={{ borderRadius: 14, marginBottom: 16 }}
          message="维护建议"
          description="优先保证简介、主题和默认偏好相互一致，这些信息会持续影响后续的大纲与章节生成。"
        />
        <Form
          form={editProjectForm}
          layout="vertical"
          style={{ marginTop: 16 }}
        >
          <Form.Item
            label="小说名称"
            name="title"
            rules={[
              { required: true, message: '请输入小说名称' },
              { max: 200, message: '名称不能超过200字' }
            ]}
          >
            <Input
              placeholder="请输入小说名称"
              showCount
              maxLength={200}
            />
          </Form.Item>

          <Form.Item
            label="小说简介"
            name="description"
            rules={[
              { max: 1000, message: '简介不能超过1000字' }
            ]}
          >
            <TextArea
              rows={4}
              placeholder="请输入小说简介（选填）"
              showCount
              maxLength={1000}
            />
          </Form.Item>

          <Form.Item
            label="小说主题"
            name="theme"
            rules={[
              { max: 500, message: '主题不能超过500字' }
            ]}
          >
            <TextArea
              rows={3}
              placeholder="请输入小说主题（选填）"
              showCount
              maxLength={500}
            />
          </Form.Item>

          <Form.Item
            label="小说类型"
            name="genre"
            rules={[
              { max: 100, message: '类型不能超过100字' }
            ]}
          >
            <Input
              placeholder="请输入小说类型，如：玄幻、都市、科幻等（选填）"
              showCount
              maxLength={100}
            />
          </Form.Item>

          <Form.Item
            label="叙事视角"
            name="narrative_perspective"
          >
            <Select
              placeholder="请选择叙事视角（选填）"
              allowClear
              options={[
                { label: '第一人称', value: '第一人称' },
                { label: '第三人称', value: '第三人称' },
                { label: '全知视角', value: '全知视角' }
              ]}
            />
          </Form.Item>

          <Form.Item
            label="目标字数"
            name="target_words"
            rules={[
              { type: 'number', min: 0, message: '目标字数不能为负数' },
              { type: 'number', max: 2147483647, message: '目标字数超出范围' }
            ]}
          >
            <InputNumber
              style={{ width: '100%' }}
              placeholder="请输入目标字数（选填，最大21亿字）"
              min={0}
              max={2147483647}
              step={1000}
              addonAfter="字"
            />
          </Form.Item>

          <Card
            size="small"
            title="默认创作偏好"
            style={{ marginBottom: 0, background: 'var(--color-fill-quaternary)' }}
          >
            <Form.Item
              label="默认创作模式"
              name="default_creative_mode"
              extra="控制整体更偏钩子、情绪、悬念、关系或爽点回收"
            >
              <Select
                placeholder="不额外偏置，保持均衡"
                allowClear
                optionLabelProp="label"
              >
                {CREATIVE_MODE_OPTIONS.map((option) => (
                  <Select.Option key={option.value} value={option.value} label={option.label}>
                    <div>{option.label}</div>
                    <div style={{ fontSize: 12, color: 'var(--color-text-tertiary)' }}>{option.description}</div>
                  </Select.Option>
                ))}
              </Select>
            </Form.Item>

            <Form.Item
              label="默认结构侧重点"
              name="default_story_focus"
            >
              <Select
                placeholder="不额外偏置，保持均衡"
                allowClear
                optionLabelProp="label"
              >
                {STORY_FOCUS_OPTIONS.map((option) => (
                  <Select.Option key={option.value} value={option.value} label={option.label}>
                    <div>{option.label}</div>
                    <div style={{ fontSize: 12, color: 'var(--color-text-tertiary)' }}>{option.description}</div>
                  </Select.Option>
                ))}
              </Select>
            </Form.Item>

            <Form.Item
              label="默认剧情阶段"
              name="default_plot_stage"
            >
              <Select
                placeholder="留空时按具体场景判断"
                allowClear
                optionLabelProp="label"
              >
                {PLOT_STAGE_OPTIONS.map((option) => (
                  <Select.Option key={option.value} value={option.value} label={option.label}>
                    <div>{option.label}</div>
                    <div style={{ fontSize: 12, color: 'var(--color-text-tertiary)' }}>{option.description}</div>
                  </Select.Option>
                ))}
              </Select>
            </Form.Item>

            <Form.Item
              label="默认创作总控"
              name="default_story_creation_brief"
              extra="用几句话定义这个项目长期遵循的创作重心、推进节奏或核心约束"
            >
              <TextArea
                rows={4}
                placeholder="例如：始终围绕主角的目标、阻力与代价推进，优先保证钩子和回报闭环。"
                showCount
                maxLength={1200}
              />
            </Form.Item>

            <Form.Item
              label="默认质量预设"
              extra="为大纲与章节生成施加统一的质量偏好"
            >
              <Form.Item name="default_quality_preset" hidden>
                <Input />
              </Form.Item>

              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fit, minmax(180px, 1fr))',
                  gap: 12,
                }}
              >
                <Card
                  hoverable
                  onClick={() => editProjectForm.setFieldValue('default_quality_preset', undefined)}
                  style={{
                    cursor: 'pointer',
                    borderStyle: 'dashed',
                    borderColor: !selectedDefaultQualityPreset ? 'var(--color-primary)' : 'var(--color-border)',
                    background: !selectedDefaultQualityPreset ? 'var(--color-primary-bg)' : 'var(--color-bg-container)',
                    boxShadow: !selectedDefaultQualityPreset ? '0 0 0 1px rgba(24, 144, 255, 0.12)' : 'none',
                  }}
                >
                  <Flex vertical gap={8}>
                    <Typography.Text strong>不额外施压</Typography.Text>
                    <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                      保持模型默认质量策略，不额外施加统一偏好。
                    </Typography.Text>
                  </Flex>
                </Card>

                {QUALITY_PRESET_OPTIONS.map((option) => {
                  const isActive = selectedDefaultQualityPreset === option.value;
                  return (
                    <Card
                      key={option.value}
                      hoverable
                      onClick={() => editProjectForm.setFieldValue('default_quality_preset', isActive ? undefined : option.value)}
                      style={{
                        cursor: 'pointer',
                        borderColor: isActive ? 'var(--color-primary)' : 'var(--color-border)',
                        background: isActive ? 'var(--color-primary-bg)' : 'var(--color-bg-container)',
                        boxShadow: isActive ? '0 0 0 1px rgba(24, 144, 255, 0.12)' : 'none',
                      }}
                    >
                      <Flex vertical gap={8}>
                        <div>
                          <Typography.Text strong>{option.label}</Typography.Text>
                          <div style={{ marginTop: 6, fontSize: 12, color: 'var(--color-text-secondary)' }}>
                            {option.description}
                          </div>
                        </div>
                        <div style={{ fontSize: 12, color: 'var(--color-text-tertiary)' }}>
                          适合：{option.bestFor}
                        </div>
                        <div style={{ fontSize: 12, color: 'var(--color-text-tertiary)' }}>
                          注意：{option.caution}
                        </div>
                      </Flex>
                    </Card>
                  );
                })}
              </div>

              <Card
                size="small"
                style={{
                  marginTop: 12,
                  borderColor: 'var(--color-border-secondary)',
                  background: 'var(--color-fill-quaternary)',
                }}
              >
                <Flex vertical gap={6}>
                  <Typography.Text strong>
                    当前预设：{selectedDefaultQualityPresetOption?.label || '不额外施压'}
                  </Typography.Text>
                  <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                    {selectedDefaultQualityPresetOption?.description || '未选择时将沿用模型默认质量策略，不额外施加统一偏好。'}
                  </Typography.Text>
                  {selectedDefaultQualityPresetOption && (
                    <>
                      <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                        适合：{selectedDefaultQualityPresetOption.bestFor}
                      </Typography.Text>
                      <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                        注意：{selectedDefaultQualityPresetOption.caution}
                      </Typography.Text>
                    </>
                  )}
                </Flex>
              </Card>
            </Form.Item>

            <Form.Item
              label="默认额外质量要求"
              name="default_quality_notes"
              extra="补充你长期想保留或压制的写作倾向，例如减少说明句、加强动作反馈等"
            >
              <TextArea
                rows={3}
                placeholder="例如：减少解释性旁白，优先用动作和对话推进信息；章尾必须保留牵引。"
                showCount
                maxLength={600}
              />
            </Form.Item>
          </Card>
        </Form>
      </Modal>

      {/* AI重新生成加载遮罩 */}
      <SSELoadingOverlay
        loading={Boolean(isRegenerating || activeTrackedWorldTask)}
        progress={regenerateProgress}
        message={regenerateMessage}
        blocking={false}
        onCancel={handleCancelRegenerateTask}
        cancelButtonLoading={isCancellingTask}
        cancelButtonDisabled={isCancellingTask || !currentTaskIdRef.current}
        modelOutput={modelOutput}
      />

      {/* 预览重新生成的内容模态框 */}
      <Modal
        title="预览重新生成的世界观"
        open={isPreviewModalVisible}
        centered
        width={900}
        onOk={handleConfirmSave}
        onCancel={handleCancelSave}
        confirmLoading={isSavingPreview}
        okText="确认替换"
        cancelText="取消"
        okButtonProps={{ danger: true }}
      >
        {newWorldData && (
          <Flex vertical gap={16} style={{ maxHeight: '60dvh', overflowY: 'auto' }}>
            <Alert type="warning" showIcon message="确认替换后，新内容将覆盖当前世界观设定。" />
            {worldSections.map(({ key, title, color }) => (
              <section key={key}>
                <Title level={5} style={{ margin: '0 0 8px' }}>{title}</Title>
                <Paragraph style={{
                  fontSize: 15,
                  lineHeight: 1.8,
                  margin: 0,
                  padding: 14,
                  background: token.colorFillAlter,
                  borderRadius: token.borderRadius,
                  borderInlineStart: `3px solid ${color}`,
                  whiteSpace: 'pre-wrap',
                  overflowWrap: 'anywhere',
                }}>
                  {newWorldData[key]}
                </Paragraph>
              </section>
            ))}
          </Flex>
        )}
      </Modal>
    </div>
  );
}
