import { InfoCircleOutlined } from '@ant-design/icons';
import type { FormInstance } from 'antd';
import { Space } from 'antd';
import ChapterExpansionPlanPreviewContent from '../components/ChapterExpansionPlanPreviewContent';
import ChapterNumberConflictConfirmContent from '../components/ChapterNumberConflictConfirmContent';
import ContinueGenerateConfirmContent from '../components/ContinueGenerateConfirmContent';
import ManualChapterCreateFormContent, {
  type ManualChapterCreateFormValues,
  type ManualChapterCreateOutlineOption,
} from '../components/ManualChapterCreateFormContent';
import { parseChapterPlan } from '../features/chapters/expansionPlan';
import { useStore } from '../store';
import type { Chapter, ChapterCreate, Project, WritingStyle } from '../types';
import { CREATION_PLOT_STAGE_OPTIONS } from './creationPresetsCore';
import {
  CREATIVE_MODE_OPTIONS,
  STORY_FOCUS_OPTIONS,
} from './generationPreferenceOptions';

type SelectionOption = {
  value: string;
  label: string;
};

type MessageApiLike = {
  error: (content: string) => void;
  success: (content: string) => void;
  warning: (content: string) => void;
};

type ModalConfirmInstance = {
  update: (config: Record<string, unknown>) => void;
  destroy: () => void;
};

type ModalInstanceApiLike = {
  confirm: (config: Record<string, unknown>) => ModalConfirmInstance;
};

type ModalConfirmApiLike = {
  confirm: (config: Record<string, unknown>) => unknown;
};

type ModalInfoApiLike = {
  info: (config: Record<string, unknown>) => unknown;
};

type ContinueGenerateChapterPreview = Pick<Chapter, 'id' | 'chapter_number' | 'title' | 'word_count'>;
type ContinueGenerateChapterContext = Pick<Chapter, 'chapter_number'>;
type WritingStylePreview = Pick<WritingStyle, 'id' | 'name'>;
type ManualCreateChapterRequest = ChapterCreate & {
  outline_id: string;
  status: Exclude<Chapter['status'], 'pending'>;
};
type ChapterApiLike = {
  createChapter: (data: ManualCreateChapterRequest) => Promise<Chapter>;
};

type ProjectApiLike = {
  getProject: (id: string) => Promise<Project>;
};

type ContinueGenerateDialogParams = {
  modal: ModalInstanceApiLike;
  chapter: ContinueGenerateChapterContext;
  sortedChapters: ContinueGenerateChapterPreview[];
  writingStyles: WritingStylePreview[];
  selectedStyleId?: WritingStyle['id'];
  selectedCreativeMode?: string;
  selectedStoryFocus?: string;
  selectedPlotStage?: string;
  targetWordCount: number;
  handleGenerate: () => Promise<void>;
  message: Pick<MessageApiLike, 'error'>;
};

type ManualCreateDialogParams = {
  modal: ModalConfirmApiLike;
  chapters: Chapter[];
  manualCreateForm: FormInstance<ManualChapterCreateFormValues>;
  sortedOutlines: ManualChapterCreateOutlineOption[];
  currentProject: Project | null;
  chapterApi: ChapterApiLike;
  projectApi: ProjectApiLike;
  refreshChapters: () => Promise<Chapter[]> | void;
  setCurrentProject: (project: Project | null) => void;
  message: MessageApiLike;
  handleDeleteChapter: (chapterId: string) => Promise<boolean>;
  getStatusText: (status: Chapter['status']) => string;
};

type ExpansionPlanPreviewDialogParams = {
  modal: ModalConfirmApiLike & ModalInfoApiLike;
  chapter: Pick<Chapter, 'chapter_number' | 'title' | 'expansion_plan'>;
  isMobile: boolean;
  message: Pick<MessageApiLike, 'error'>;
};

const resolveOptionLabel = (
  options: SelectionOption[] | undefined,
  value: string | undefined,
  fallback = '未选择',
): string => {
  if (!value) {
    return fallback;
  }

  return options?.find((item) => item.value === value)?.label || value;
};

export const openContinueGenerateDialog = ({
  modal,
  chapter,
  sortedChapters,
  writingStyles,
  selectedStyleId,
  selectedCreativeMode,
  selectedStoryFocus,
  selectedPlotStage,
  targetWordCount,
  handleGenerate,
  message,
}: ContinueGenerateDialogParams): void => {
  const previousChapters = sortedChapters.filter((item) => item.chapter_number < chapter.chapter_number);
  const selectedStyle = writingStyles.find((item) => item.id === selectedStyleId);
  const creativeModeLabel = resolveOptionLabel(CREATIVE_MODE_OPTIONS, selectedCreativeMode);
  const storyFocusLabel = resolveOptionLabel(STORY_FOCUS_OPTIONS, selectedStoryFocus);
  const plotStageLabel = resolveOptionLabel(CREATION_PLOT_STAGE_OPTIONS, selectedPlotStage);

  const restoreState = {
    okButtonProps: { danger: true, loading: false },
    cancelButtonProps: { disabled: false },
    closable: true,
    maskClosable: true,
    keyboard: true,
  };

  const instance = modal.confirm({
    title: '确认继续生成',
    width: 700,
    centered: true,
    content: (
      <ContinueGenerateConfirmContent
        selectedStyleName={selectedStyle?.name}
        creativeModeLabel={creativeModeLabel}
        storyFocusLabel={storyFocusLabel}
        plotStageLabel={plotStageLabel}
        targetWordCount={targetWordCount}
        previousChapters={previousChapters}
      />
    ),
    okText: '继续生成',
    okButtonProps: { danger: true },
    cancelText: '取消',
    onOk: async () => {
      instance.update({
        okButtonProps: { danger: true, loading: true },
        cancelButtonProps: { disabled: true },
        closable: false,
        maskClosable: false,
        keyboard: false,
      });

      try {
        if (!selectedStyleId) {
          message.error('请先选择写作风格');
          instance.update(restoreState);
          return;
        }

        await handleGenerate();
        instance.destroy();
      } catch {
        instance.update(restoreState);
      }
    },
  });
};

export const openManualCreateChapterDialog = ({
  modal,
  chapters,
  manualCreateForm,
  sortedOutlines,
  currentProject,
  chapterApi,
  projectApi,
  refreshChapters,
  setCurrentProject,
  message,
  handleDeleteChapter,
  getStatusText,
}: ManualCreateDialogParams): void => {
  if (!currentProject) {
    return;
  }

  const nextChapterNumber = chapters.length > 0
    ? Math.max(...chapters.map((chapter) => chapter.chapter_number)) + 1
    : 1;

  const createChapter = async (values: ManualChapterCreateFormValues): Promise<void> => {
    if (useStore.getState().currentProject?.id !== currentProject.id) return;
    try {
      await chapterApi.createChapter({
        project_id: currentProject.id,
        ...values,
      });
    } catch (error) {
      const err = error as Error;
      message.error(`创建章节失败：${err.message || '未知错误'}`);
      throw error;
    }

    message.success('章节创建成功');
    manualCreateForm.resetFields();
    try {
      await refreshChapters();
      const updatedProject = await projectApi.getProject(currentProject.id);
      if (useStore.getState().currentProject?.id === currentProject.id) {
        setCurrentProject(updatedProject);
      }
    } catch {
      if (useStore.getState().currentProject?.id === currentProject.id) {
        message.warning('章节已创建，但项目数据暂时无法刷新。');
      }
    }
  };

  modal.confirm({
    title: '手动创建章节',
    width: 600,
    centered: true,
    content: (
      <ManualChapterCreateFormContent
        form={manualCreateForm}
        nextChapterNumber={nextChapterNumber}
        sortedOutlines={sortedOutlines}
      />
    ),
    okText: '创建章节',
    cancelText: '取消',
    onOk: async () => {
      const values = await manualCreateForm.validateFields();
      const conflictChapter = chapters.find((chapter) => chapter.chapter_number === values.chapter_number);

      if (conflictChapter) {
        modal.confirm({
          title: '章节序号冲突',
          icon: <InfoCircleOutlined style={{ color: '#ff4d4f' }} />,
          width: 500,
          centered: true,
          content: (
            <ChapterNumberConflictConfirmContent
              chapterNumber={values.chapter_number}
              conflictChapter={conflictChapter}
              statusText={getStatusText(conflictChapter.status)}
            />
          ),
          okText: '删除已有章节并创建',
          okButtonProps: { danger: true },
          cancelText: '取消',
          onOk: async () => {
            if (useStore.getState().currentProject?.id !== currentProject.id) return;
            const deleted = await handleDeleteChapter(conflictChapter.id);
            if (!deleted || useStore.getState().currentProject?.id !== currentProject.id) return;
            await createChapter(values);
          },
        });

        return Promise.reject();
      }

      await createChapter(values);
    },
  });
};

export const openExpansionPlanPreviewDialog = ({
  modal,
  chapter,
  isMobile,
  message,
}: ExpansionPlanPreviewDialogParams): void => {
  if (!chapter.expansion_plan) {
    return;
  }

  try {
    const planData = parseChapterPlan(chapter.expansion_plan);

    modal.info({
      title: (
        <Space style={{ flexWrap: 'wrap' }}>
          <InfoCircleOutlined style={{ color: 'var(--color-primary)' }} />
          <span style={{ wordBreak: 'break-word' }}>{`第 ${chapter.chapter_number} 章扩写计划`}</span>
        </Space>
      ),
      width: isMobile ? 'calc(100vw - 32px)' : 800,
      centered: true,
      style: isMobile
        ? {
            maxWidth: 'calc(100vw - 32px)',
            margin: '0 auto',
            padding: '0 16px',
          }
        : undefined,
      styles: {
        body: {
          maxHeight: isMobile ? 'calc(100vh - 200px)' : 'calc(80vh - 110px)',
          overflowY: 'auto',
        },
      },
      content: (
        <ChapterExpansionPlanPreviewContent
          chapterTitle={chapter.title}
          isMobile={isMobile}
          planData={planData}
        />
      ),
      okText: '关闭',
    });
  } catch (error) {
    console.error('Failed to load expansion plan:', error);
    message.error('加载扩写计划失败');
  }
};
