import React, { useState, useEffect, useCallback, useRef } from 'react';
import { isAnalysisTaskRetrying } from '../../utils/analysisTasks';
import { useParams, useNavigate } from 'react-router-dom';
import { Alert, Button, Space, Switch, Drawer, message, Progress, theme, Typography } from 'antd';
import {
  ArrowLeftOutlined,
  EyeOutlined,
  EyeInvisibleOutlined,
  MenuOutlined,
  ReloadOutlined,
  LeftOutlined,
  RightOutlined,
} from '@ant-design/icons';
import { api } from '../../services/core/httpClient';
import { trackedChapterApi } from '../../features/chapters/trackedClient';
import { startChapterAnalysisPolling } from '../../features/chapters/analysisPollingRuntime';
import {
  claimBackgroundTaskPolling,
  releaseBackgroundTaskPolling,
} from '../../features/background-tasks/commands';
import { isRequestCancelledError } from '../../services/core/httpClient';
import type { AnalysisTask } from '../../types';
import AnnotatedText, { type MemoryAnnotation } from '../../components/AnnotatedText';
import InlineDeferredPanel from '../../components/InlineDeferredPanel';
import MemorySidebar from '../../components/MemorySidebar';
import { designDisplayFont } from '../../theme/themeConfig';
import { getApiErrorMessage } from '../../utils/httpError';
import { useMobileLayout } from '../../hooks/useMobileLayout';

const { Title, Text } = Typography;
const CHAPTER_ANALYSIS_POLL_INTERVAL_MS = 2000;
const CHAPTER_ANALYSIS_POLL_TIMEOUT_MS = 16 * 60 * 1000;
let nextChapterReaderPollingOwnerId = 0;

type ActiveAnalysisTask = Pick<AnalysisTask, 'status' | 'error_code' | 'progress'>;
type AnalysisTaskActivityState = ActiveAnalysisTask | null | undefined;

const isAnalysisTaskActive = (task: AnalysisTaskActivityState): task is ActiveAnalysisTask => (
  task?.status === 'pending' ||
  task?.status === 'running' ||
  isAnalysisTaskRetrying(task)
);

interface ChapterData {
  id: string;
  project_id?: string;
  chapter_number: number;
  title: string;
  content: string;
  word_count: number;
}

interface AnnotationsData {
  chapter_id: string;
  chapter_number: number;
  title: string;
  word_count: number;
  annotations: MemoryAnnotation[];
  has_analysis: boolean;
  summary: {
    total_annotations: number;
    hooks: number;
    foreshadows: number;
    plot_points: number;
    character_events: number;
  };
}

interface NavigationData {
  current: {
    id: string;
    chapter_number: number;
    title: string;
  };
  previous: {
    id: string;
    chapter_number: number;
    title: string;
  } | null;
  next: {
    id: string;
    chapter_number: number;
    title: string;
  } | null;
}

/**
 * 章节阅读器页面
 * 展示带有记忆标注的章节内容
 */
const ChapterReader: React.FC = () => {
  const { chapterId } = useParams<{ chapterId: string }>();
  const navigate = useNavigate();

  const { token } = theme.useToken();

  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [chapter, setChapter] = useState<ChapterData | null>(null);
  const [annotationsData, setAnnotationsData] = useState<AnnotationsData | null>(null);
  const [showAnnotations, setShowAnnotations] = useState(true);
  const [activeAnnotationId, setActiveAnnotationId] = useState<string | undefined>();
  const [sidebarVisible, setSidebarVisible] = useState(false);
  const [analyzing, setAnalyzing] = useState(false);
  const [analysisProgress, setAnalysisProgress] = useState(0);
  const [navigation, setNavigation] = useState<NavigationData | null>(null);
  const isMobile = useMobileLayout();
  const stopAnalysisPollingRuntimeRef = useRef<(() => void) | null>(null);
  const analysisPollingTaskIdRef = useRef<string | null>(null);
  const analysisPollingOwnerIdRef = useRef<string | null>(null);
  const analysisPollTimeoutRef = useRef<number | null>(null);
  const analyzingRef = useRef(false);
  const loadAbortRef = useRef<AbortController | null>(null);
  const chapterIdRef = useRef<string | undefined>(chapterId);

  if (analysisPollingOwnerIdRef.current === null) {
    nextChapterReaderPollingOwnerId += 1;
    analysisPollingOwnerIdRef.current = `chapter-reader-session:${nextChapterReaderPollingOwnerId}`;
  }

  const sanitizeAnnotationsData = useCallback(
    (loadedAnnotationsData: AnnotationsData | null, chapterContent: string) => {
      if (!loadedAnnotationsData) {
        return null;
      }

      const validAnnotations = loadedAnnotationsData.annotations.filter(
        (annotation: MemoryAnnotation) =>
          annotation.position >= 0 && annotation.position < chapterContent.length,
      );
      const invalidCount = loadedAnnotationsData.annotations.length - validAnnotations.length;

      if (invalidCount > 0) {
        console.warn(
          `${invalidCount} annotation positions are invalid; rendering ${validAnnotations.length} valid annotations only.`,
        );
      }

      return {
        ...loadedAnnotationsData,
        annotations: validAnnotations,
      };
    },
    [],
  );

  const abortPendingLoad = useCallback(() => {
    loadAbortRef.current?.abort();
    loadAbortRef.current = null;
  }, []);

  const stopAnalysisPolling = useCallback(() => {
    const activeTaskId = analysisPollingTaskIdRef.current;
    stopAnalysisPollingRuntimeRef.current?.();
    stopAnalysisPollingRuntimeRef.current = null;
    analysisPollingTaskIdRef.current = null;
    if (activeTaskId && analysisPollingOwnerIdRef.current) {
      releaseBackgroundTaskPolling(activeTaskId, analysisPollingOwnerIdRef.current);
    }
    if (analysisPollTimeoutRef.current) {
      window.clearTimeout(analysisPollTimeoutRef.current);
      analysisPollTimeoutRef.current = null;
    }
  }, []);

  useEffect(() => {
    chapterIdRef.current = chapterId;
  }, [chapterId]);

  const startAnalysisPolling = useCallback(
    (taskId: string | null, resolvedProjectId?: string, chapterContent?: string) => {
      if (!chapterId || !taskId || !analysisPollingOwnerIdRef.current) {
        return;
      }

      stopAnalysisPolling();
      analysisPollingTaskIdRef.current = taskId;
      claimBackgroundTaskPolling(taskId, analysisPollingOwnerIdRef.current);
      const isCurrentChapter = (isOwnerActive: () => boolean) => (
        isOwnerActive() && chapterIdRef.current === chapterId
      );

      stopAnalysisPollingRuntimeRef.current = startChapterAnalysisPolling({
        pollTask: (isOwnerActive) => trackedChapterApi.getChapterAnalysisStatus(
          chapterId,
          resolvedProjectId,
          undefined,
          () => isCurrentChapter(isOwnerActive),
        ),
        isRetrying: isAnalysisTaskRetrying,
        isCancelledError: isRequestCancelledError,
        onTask: (statusRes) => {
          setAnalysisProgress(statusRes.progress || 0);
          if (statusRes.status === 'failed' && isAnalysisTaskRetrying(statusRes)) {
            message.loading({
              content: statusRes.error_message || '章节分析正在自动重试，请稍候...',
              key: 'analyze',
              duration: 0,
            });
          }
        },
        onMissingTask: () => {
          setAnalyzing(false);
          setAnalysisProgress(0);
          message.destroy('analyze');
          stopAnalysisPolling();
        },
        onCompleted: async (_statusRes, isOwnerActive) => {
          const annotationsRes = await api.get<unknown, AnnotationsData>(
            `/chapters/${chapterId}/annotations`,
          );
          if (!isCurrentChapter(isOwnerActive)) return;

          setAnnotationsData(sanitizeAnnotationsData(annotationsRes, chapterContent ?? ''));
          setAnalysisProgress(100);
          setAnalyzing(false);
          message.success({ content: '分析完成！', key: 'analyze' });
          stopAnalysisPolling();
        },
        onFailed: (statusRes) => {
          setAnalyzing(false);
          if (statusRes.auto_recovered) {
            message.warning({
              content: `分析任务已自动恢复：${statusRes.error_message || '请稍后重试'}`,
              key: 'analyze',
            });
          } else {
            message.error({
              content: `分析失败：${statusRes.error_message || '未知错误'}`,
              key: 'analyze',
            });
          }
          stopAnalysisPolling();
        },
        onPollingError: (err, exhausted) => {
          console.error('轮询分析状态失败:', err);
          if (!exhausted || chapterIdRef.current !== chapterId) return;

          setAnalyzing(false);
          message.error({
            content: '章节分析状态同步失败，请刷新页面确认最新结果',
            key: 'analyze',
          });
          stopAnalysisPolling();
        },
      }, {
        intervalMs: CHAPTER_ANALYSIS_POLL_INTERVAL_MS,
        stopOnMissingTask: true,
      });

      analysisPollTimeoutRef.current = window.setTimeout(() => {
        stopAnalysisPolling();
        if (analyzingRef.current) {
          setAnalyzing(false);
          message.warning({ content: '分析耗时较长，请稍后刷新查看结果', key: 'analyze' });
        }
      }, CHAPTER_ANALYSIS_POLL_TIMEOUT_MS);
    },
    [chapterId, sanitizeAnnotationsData, stopAnalysisPolling],
  );

  const loadChapterData = useCallback(async () => {
    if (!chapterId) {
      return;
    }

    abortPendingLoad();
    const abortController = new AbortController();
    loadAbortRef.current = abortController;

    try {
      setLoading(true);
      setError(null);
      setAnalyzing(false);
      setAnalysisProgress(0);
      message.destroy('analyze');

      const requestConfig = { signal: abortController.signal };

      // Load chapter content, annotations, navigation, and analysis status in parallel
      // The API interceptor already unwraps response.data
      const [chapterData, loadedAnnotationsData, navigationData, analysisStatus] = await Promise.all([
        api.get<unknown, ChapterData>(`/chapters/${chapterId}`, requestConfig).catch(err => {
          console.error('Failed to load chapter:', err);
          throw err;
        }),
        api.get<unknown, AnnotationsData>(`/chapters/${chapterId}/annotations`, requestConfig).catch(err => {
          if (isRequestCancelledError(err)) {
            throw err;
          }
          console.warn('Failed to load annotations:', err);
          return null;
        }),
        api.get<unknown, NavigationData>(`/chapters/${chapterId}/navigation`, requestConfig).catch(err => {
          if (isRequestCancelledError(err)) {
            throw err;
          }
          console.warn('Failed to load chapter navigation:', err);
          return null;
        }),
        trackedChapterApi.getChapterAnalysisStatus(chapterId, undefined, requestConfig).catch(err => {
          if (isRequestCancelledError(err)) {
            throw err;
          }
          console.warn('Failed to load chapter analysis status:', err);
          return null;
        }),
      ]);

      if (abortController.signal.aborted || loadAbortRef.current !== abortController) {
        return;
      }

      // Validate chapter payload
      if (!chapterData || !chapterData.content) {
        throw new Error('\u7ae0\u8282\u6570\u636e\u65e0\u6548\uff1a\u7f3a\u5c11\u5185\u5bb9');
      }

      setChapter(chapterData);
      setNavigation(navigationData);
      setAnnotationsData(sanitizeAnnotationsData(loadedAnnotationsData, chapterData.content));

      if (isAnalysisTaskActive(analysisStatus)) {
        setAnalyzing(true);
        setAnalysisProgress(analysisStatus.progress || 0);
        message.loading({ content: '正在恢复章节分析状态...', key: 'analyze', duration: 0 });
        startAnalysisPolling(analysisStatus.task_id, chapterData.project_id, chapterData.content);
      } else {
        setAnalyzing(false);
        setAnalysisProgress(0);
      }
    } catch (err: unknown) {
      if (isRequestCancelledError(err) || abortController.signal.aborted) {
        return;
      }
      console.error('Failed to load chapter reader data:', err);
      setError(getApiErrorMessage(err, '\u52a0\u8f7d\u5931\u8d25'));
    } finally {
      if (loadAbortRef.current === abortController) {
        loadAbortRef.current = null;
        setLoading(false);
      }
    }
  }, [abortPendingLoad, chapterId, sanitizeAnnotationsData, startAnalysisPolling]);

  useEffect(() => {
    analyzingRef.current = analyzing;
  }, [analyzing]);

  useEffect(() => {
    if (chapterId) {
      void loadChapterData();
    }
    return () => {
      abortPendingLoad();
      stopAnalysisPolling();
    };
  }, [abortPendingLoad, chapterId, loadChapterData, stopAnalysisPolling]);

  const handleAnnotationClick = (annotation: MemoryAnnotation) => {
    setActiveAnnotationId(annotation.id);
    // 移动端显示侧边栏
    if (isMobile) {
      setSidebarVisible(true);
    }
  };

  const handleBackClick = () => {
    navigate(-1);
  };

  const handlePreviousChapter = () => {
    if (navigation?.previous) {
      navigate(`/chapters/${navigation.previous.id}/reader`);
    }
  };

  const handleNextChapter = () => {
    if (navigation?.next) {
      navigate(`/chapters/${navigation.next.id}/reader`);
    }
  };

  const handleReanalyze = async () => {
    if (!chapterId) return;

    stopAnalysisPolling();

    try {
      const isCurrentChapter = () => chapterIdRef.current === chapterId;
      const existingStatus = await trackedChapterApi.getChapterAnalysisStatus(
        chapterId,
        chapter?.project_id,
        undefined,
        isCurrentChapter,
      );
      if (!isCurrentChapter()) return;
      if (isAnalysisTaskActive(existingStatus)) {
        setAnalyzing(true);
        setAnalysisProgress(existingStatus.progress || 0);
        message.loading({
          content: '章节分析仍在进行，已恢复进度同步...',
          key: 'analyze',
          duration: 0,
        });
        startAnalysisPolling(existingStatus.task_id, chapter?.project_id, chapter?.content);
        return;
      }

      setAnalyzing(true);
      setAnalysisProgress(0);
      message.loading({ content: '开始分析章节...', key: 'analyze', duration: 0 });

      const created = await trackedChapterApi.triggerChapterAnalysis(chapterId, chapter?.project_id);
      if (!isCurrentChapter()) return;
      startAnalysisPolling(created.task_id, chapter?.project_id, chapter?.content);
    } catch (err: unknown) {
      if (chapterIdRef.current !== chapterId) return;
      stopAnalysisPolling();
      setAnalyzing(false);
      message.error({
        content: getApiErrorMessage(err, '触发分析失败'),
        key: 'analyze'
      });
    }
  };

  if (loading) {
    return (
      <div
        style={{
          minHeight: '100dvh',
          padding: isMobile ? '24px 12px' : '32px 16px',
          background: `linear-gradient(180deg, ${token.colorBgLayout} 0%, color-mix(in srgb, ${token.colorPrimary} 6%, ${token.colorBgLayout} 94%) 100%)`,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}
      >
        <div style={{ width: 'min(640px, 100%)' }}>
          <InlineDeferredPanel
            eyebrow="Reading Desk"
            title="恢复章节正文与标注工作台"
            message="当前正在读取章节正文、记忆标注、上下章导航与分析状态。原有章节加载、分析恢复和导航切换逻辑保持不变。"
            minHeight={300}
            tags={[
              { label: '正文加载中', color: 'processing' },
              { label: '标注与记忆恢复', color: 'blue' },
              { label: '导航状态同步', color: 'default' },
            ]}
          />
        </div>
      </div>
    );
  }

  if (error || !chapter) {
    return (
      <div style={{ padding: 24 }}>
        <Alert
          message="加载失败"
          description={error || '章节不存在'}
          type="error"
          showIcon
        />
        <Button onClick={handleBackClick} style={{ marginTop: 16 }}>
          返回
        </Button>
      </div>
    );
  }

  const annotationItems = annotationsData?.annotations ?? [];
  const hasAnnotations = annotationItems.length > 0;
  const desktopSidebarVisible = Boolean(hasAnnotations && !isMobile);
  const toolbarButtonStyle = isMobile ? { paddingInline: 9 } : undefined;
  const pageButtonStyle: React.CSSProperties = {
    minWidth: 0,
    height: 'auto',
    paddingBlock: 8,
    whiteSpace: 'normal',
    overflowWrap: 'anywhere',
  };
  const sidebar = (
    <MemorySidebar
      annotations={annotationItems}
      activeAnnotationId={activeAnnotationId}
      scrollToAnnotation={activeAnnotationId}
      onAnnotationClick={(annotation) => {
        setActiveAnnotationId(annotation.id);
        setShowAnnotations(true);
        setSidebarVisible(false);
      }}
    />
  );

  return (
    <div style={{
      height: '100dvh', display: 'flex', flexDirection: 'column', overflow: 'auto',
      color: token.colorText, background: token.colorBgContainer,
    }}>
      <header style={{
        padding: isMobile ? '12px 14px' : '16px 24px',
        borderBottom: `1px solid ${token.colorBorderSecondary}`,
        display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 12,
      }}>
        <div style={{ flex: '1 1 320px', minWidth: 0 }}>
          <Title level={2} style={{
            margin: 0, fontFamily: designDisplayFont, fontSize: isMobile ? 19 : 23, overflowWrap: 'anywhere',
          }}>
            第{chapter.chapter_number}章 · {chapter.title}
          </Title>
          <Text type="secondary" style={{ fontSize: 13 }}>
            {chapter.word_count} 字 · {hasAnnotations ? `共有 ${annotationsData?.summary.total_annotations ?? annotationItems.length} 个标注` : '暂无分析标注'}
          </Text>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <Button style={toolbarButtonStyle} icon={<ArrowLeftOutlined />} onClick={handleBackClick}>返回</Button>
          <Button
            style={toolbarButtonStyle}
            icon={<LeftOutlined />}
            onClick={handlePreviousChapter}
            disabled={!navigation?.previous}
            title={navigation?.previous ? `上一章: ${navigation.previous.title}` : '已是第一章'}
          >
            上一章
          </Button>
          <Button
            style={toolbarButtonStyle}
            icon={<RightOutlined />}
            onClick={handleNextChapter}
            disabled={!navigation?.next}
            title={navigation?.next ? `下一章: ${navigation.next.title}` : '已是最后一章'}
          >
            下一章
          </Button>
          <Button style={toolbarButtonStyle} icon={<ReloadOutlined />} onClick={handleReanalyze} loading={analyzing} disabled={analyzing}>
            {analyzing ? '分析中...' : '重新分析'}
          </Button>
          {hasAnnotations && (
            <Space size={6}>
              <Switch
                aria-label="显示标注"
                checked={showAnnotations}
                onChange={setShowAnnotations}
                checkedChildren={<EyeOutlined />}
                unCheckedChildren={<EyeInvisibleOutlined />}
              />
              <Text style={{ fontSize: 13 }}>{isMobile ? '标注' : '显示标注'}</Text>
            </Space>
          )}
          {hasAnnotations && isMobile && (
            <Button style={toolbarButtonStyle} icon={<MenuOutlined />} onClick={() => setSidebarVisible(true)}>分析</Button>
          )}
        </div>
        {analyzing && (
          <div style={{ width: '100%' }}>
            <Text type="secondary">正在分析章节...</Text>
            <Progress percent={analysisProgress} size="small" status="active" />
          </div>
        )}
      </header>

      <div style={{ flex: 1, display: 'flex', minHeight: 200 }}>
        <article style={{ flex: 1, minWidth: 0, overflowY: 'auto', padding: isMobile ? 16 : '32px 5%' }}>
          <div style={{ maxWidth: '46rem', margin: '0 auto' }}>
            {!hasAnnotations && (
              <Alert
                message="暂无分析数据"
                description="该章节尚未进行章节分析，无法显示记忆标注。"
                type="info"
                showIcon
                style={{ marginBottom: 20 }}
              />
            )}
            <AnnotatedText
              content={chapter.content}
              annotations={showAnnotations ? annotationItems : []}
              onAnnotationClick={handleAnnotationClick}
              activeAnnotationId={activeAnnotationId}
              scrollToAnnotation={activeAnnotationId}
              style={{ fontSize: isMobile ? 16 : 18 }}
            />
            <nav style={{
              display: 'grid', gridTemplateColumns: 'repeat(2, minmax(0, 1fr))', gap: 12,
              marginTop: 32, paddingTop: 20, borderTop: `1px solid ${token.colorBorderSecondary}`,
            }}>
              <Button
                style={pageButtonStyle}
                icon={<LeftOutlined />}
                onClick={handlePreviousChapter}
                disabled={!navigation?.previous}
              >
                {navigation?.previous
                  ? (isMobile ? `上一章 · 第${navigation.previous.chapter_number}章` : `上一章: 第${navigation.previous.chapter_number}章 ${navigation.previous.title}`)
                  : '已是第一章'}
              </Button>
              <Button
                style={pageButtonStyle}
                type="primary"
                icon={<RightOutlined />}
                onClick={handleNextChapter}
                disabled={!navigation?.next}
                iconPosition="end"
              >
                {navigation?.next
                  ? (isMobile ? `下一章 · 第${navigation.next.chapter_number}章` : `下一章: 第${navigation.next.chapter_number}章 ${navigation.next.title}`)
                  : '已是最后一章'}
              </Button>
            </nav>
          </div>
        </article>
        {desktopSidebarVisible && (
          <aside style={{
            flex: '0 0 clamp(260px, 28vw, 360px)', overflowY: 'auto',
            borderLeft: `1px solid ${token.colorBorderSecondary}`, background: token.colorFillAlter,
          }}>
            {sidebar}
          </aside>
        )}
      </div>

      {isMobile && hasAnnotations && (
        <Drawer
          title="章节分析"
          placement="right"
          onClose={() => setSidebarVisible(false)}
          open={sidebarVisible}
          width="min(360px, calc(100vw - 24px))"
          styles={{ body: { padding: 0 } }}
        >
          {sidebar}
        </Drawer>
      )}
    </div>
  );
};

export default ChapterReader;
