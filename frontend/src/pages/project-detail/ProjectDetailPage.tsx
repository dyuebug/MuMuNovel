import ProjectStatsBar from '../../components/ProjectStatsBar';
import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useParams, useNavigate, Outlet, Link, useLocation } from 'react-router-dom';
import { Layout, Menu, Button, Drawer, Typography, theme } from 'antd';
import {
  ArrowLeftOutlined,
  FileTextOutlined,
  TeamOutlined,
  BookOutlined,
  CloseOutlined,
  GlobalOutlined,
  MenuFoldOutlined,
  MenuUnfoldOutlined,
  ApartmentOutlined,
  BankOutlined,
  EditOutlined,
  FundOutlined,
  BarChartOutlined,
  TrophyOutlined,
  BulbOutlined,
  CloudOutlined,
  MoonOutlined,
  RobotOutlined,
} from '@ant-design/icons';
import { useStore } from '../../store';
import type { Project } from '../../types';
import { invalidateAllProjectCollectionFreshness } from '../../features/projects/collectionRefresh';
import {
  preloadProjectPage,
  preloadProjectNavigationPages,
  shouldSkipProjectNavigationPreload,
} from '../../routes/projectPageLoaders';
import { projectApi } from '../../services/modules/projects';
import { isRequestCancelledError } from '../../services/core/httpClient';
import InlineDeferredPanel from '../../components/InlineDeferredPanel';
import { ProjectWorkflowStatePanel } from '../../features/projects/workflow';
import { ProjectRuntimeMetricsPanel } from '../../features/projects/metrics';
import { useNovelAutopilotProjectDataSync } from '../../features/novel-autopilot/useNovelAutopilotProjectDataSync';
import ThemeSwitch from '../../components/ThemeSwitch';
import { useThemeMode } from '../../theme/useThemeMode';
import { designDisplayFont } from '../../theme/themeConfig';
import { getStoredSidebarCollapsed, setStoredSidebarCollapsed } from '../../utils/sidebarState';
import { VERSION_INFO } from '../../config/version';
import { useShallow } from 'zustand/react/shallow';
import { useMobileLayout } from '../../hooks/useMobileLayout';

const { Header, Sider, Content } = Layout;
const { Title, Text } = Typography;

const projectLoadPromises = new Map<string, Promise<Project>>();

const WORKSPACE_PAGES = [
  { key: 'autopilot', title: '自动创作', icon: <RobotOutlined /> },
  { key: 'world-setting', title: '世界设定', icon: <GlobalOutlined /> },
  { key: 'characters', title: '角色管理', icon: <TeamOutlined /> },
  { key: 'organizations', title: '组织管理', icon: <BankOutlined /> },
  { key: 'careers', title: '职业管理', icon: <TrophyOutlined /> },
  { key: 'relationships', title: '关系管理', icon: <ApartmentOutlined /> },
  { key: 'outline', title: '大纲管理', icon: <FileTextOutlined /> },
  { key: 'chapters', title: '章节管理', icon: <BookOutlined /> },
  { key: 'chapter-analysis', title: '剧情分析', icon: <FundOutlined /> },
  { key: 'foreshadows', title: '伏笔管理', icon: <BulbOutlined /> },
] as const;

const WORKSPACE_TOOLS = [
  { key: 'writing-styles', title: '写作风格', icon: <EditOutlined /> },
  { key: 'prompt-workshop', title: '提示词工坊', icon: <CloudOutlined /> },
] as const;

const WORKSPACE_GROUPS = [
  { label: '创作管理', pages: WORKSPACE_PAGES },
  { label: '创作工具', pages: WORKSPACE_TOOLS },
] as const;

const WORKSPACE_ITEMS = [...WORKSPACE_PAGES, ...WORKSPACE_TOOLS];
const SHELL_INK = '#f7f1e8';
const SIDEBAR_BACKGROUND = '#1d1916';
const HEADER_BACKGROUND = 'linear-gradient(115deg, #201b18, #483028)';
const HEADER_HEIGHT = 60;
const ICON_BUTTON_STYLE = {
  color: SHELL_INK,
  width: 36,
  height: 36,
  padding: 0,
  flexShrink: 0,
} as const;

const OUTLET_CONTAINER_STYLE = {
  flex: 1,
  minHeight: 0,
  overflowY: 'auto',
  overflowX: 'hidden',
  display: 'flex',
  flexDirection: 'column',
} as const;


const ProjectPageOutletContainer = memo(function ProjectPageOutletContainer() {
  return (
    <div style={OUTLET_CONTAINER_STYLE}>
      <Outlet />
    </div>
  );
});

export default function ProjectDetail() {
  const { projectId } = useParams<{ projectId: string }>();
  const navigate = useNavigate();
  const location = useLocation();
  const isAutopilotPage = location.pathname.includes('/autopilot');
  useNovelAutopilotProjectDataSync(projectId, !isAutopilotPage);
  const [collapsed, setCollapsed] = useState<boolean>(() => getStoredSidebarCollapsed());
  const [drawerVisible, setDrawerVisible] = useState(false);
  const [runtimeMetricsVisible, setRuntimeMetricsVisible] = useState(false);
  const mobile = useMobileLayout();
  const [projectLoadError, setProjectLoadError] = useState<string | null>(null);
  const prefetchedNavigationTargetsRef = useRef<Set<string>>(new Set());
  const projectLoadAbortRef = useRef<AbortController | null>(null);
  const activeProjectIdRef = useRef<string | null>(projectId ?? null);
  const { token } = theme.useToken();
  const { mode, setMode } = useThemeMode();
  const sidebarCollapsed = !mobile && collapsed;
  const cycleThemeMode = () => {
    const nextMode = mode === 'light' ? 'dark' : mode === 'dark' ? 'system' : 'light';
    setMode(nextMode);
  };
  const collapsedThemeIcon = mode === 'light' ? <BulbOutlined /> : mode === 'dark' ? <MoonOutlined /> : <CloudOutlined />;
  const navigateHome = useCallback(() => {
    navigate('/');
  }, [navigate]);

  useEffect(() => {
    activeProjectIdRef.current = projectId ?? null;
    setRuntimeMetricsVisible(false);
  }, [projectId]);

  useEffect(() => {
    if (!mobile) {
      setDrawerVisible(false);
    }
  }, [mobile]);

  useEffect(() => {
    setStoredSidebarCollapsed(collapsed);
  }, [collapsed]);

  useEffect(() => {
    if (!projectId || shouldSkipProjectNavigationPreload()) {
      return;
    }

    const windowWithIdleCallback = window as Window & typeof globalThis & {
      requestIdleCallback?: (callback: IdleRequestCallback, options?: IdleRequestOptions) => number;
      cancelIdleCallback?: (handle: number) => void;
    };

    let cancelled = false;
    let timeoutId: number | null = null;
    let idleHandle: number | null = null;

    const runPreload = () => {
      if (cancelled) {
        return;
      }

      void preloadProjectNavigationPages({ delayMs: 120 });
    };

    if (typeof windowWithIdleCallback.requestIdleCallback === 'function') {
      idleHandle = windowWithIdleCallback.requestIdleCallback(runPreload, { timeout: 1800 });
    } else {
      timeoutId = window.setTimeout(runPreload, 600);
    }

    return () => {
      cancelled = true;
      if (timeoutId !== null) {
        window.clearTimeout(timeoutId);
      }
      if (idleHandle !== null && typeof windowWithIdleCallback.cancelIdleCallback === 'function') {
        windowWithIdleCallback.cancelIdleCallback(idleHandle);
      }
    };
  }, [projectId]);

  const {
    currentProjectId,
    currentProjectTitle,
    currentProjectCharacterCount,
    currentProjectChapterCount,
    currentProjectCurrentWords,
    setCurrentProject,
    clearProjectData,
    outlineCount,
  } = useStore(useShallow((state) => ({
    currentProjectId: state.currentProject?.id ?? null,
    currentProjectTitle: state.currentProject?.title ?? '',
    currentProjectCharacterCount: state.currentProject?.character_count ?? 0,
    currentProjectChapterCount: state.currentProject?.chapter_count ?? 0,
    currentProjectCurrentWords: state.currentProject?.current_words ?? 0,
    setCurrentProject: state.setCurrentProject,
    clearProjectData: state.clearProjectData,
    outlineCount: state.outlines.length,
  })));
  const menuItems = useMemo(() => {
    const groups = WORKSPACE_GROUPS.map(({ label, pages }) => ({
      type: 'group' as const,
      label,
      children: pages.map(({ key, title, icon }) => {
        const path = `/project/${projectId}/${key}`;
        const prefetch = () => {
          if (key === 'world-setting' || key === 'writing-styles' || key === 'prompt-workshop') return;
          const target = `${projectId}:${key}`;
          if (prefetchedNavigationTargetsRef.current.has(target)) return;
          prefetchedNavigationTargetsRef.current.add(target);
          void preloadProjectPage(key);
        };
        return {
          key,
          icon,
          style: mobile ? undefined : { height: 36, lineHeight: '36px' },
          label: (
            <Link to={path} onMouseEnter={prefetch} onFocus={prefetch} onPointerDown={prefetch} onTouchStart={prefetch}>
              {title}
            </Link>
          ),
        };
      }),
    }));
    return sidebarCollapsed ? groups.flatMap((group) => group.children) : groups;
  }, [mobile, projectId, sidebarCollapsed]);

  useEffect(() => {
    let cancelled = false;
    const effectProjectId = projectId ?? null;

    const loadProjectData = async (id: string) => {
      setProjectLoadError(null);

      projectLoadAbortRef.current?.abort();
      const abortController = new AbortController();
      projectLoadAbortRef.current = abortController;

      let loadPromise = projectLoadPromises.get(id);
      if (!loadPromise) {
        loadPromise = (async () => {
          try {
            return await projectApi.getProject(id, { signal: abortController.signal });
          } finally {
            projectLoadPromises.delete(id);
          }
        })();

        projectLoadPromises.set(id, loadPromise);
      }

      try {
        const project = await loadPromise;
        if (
          cancelled
          || abortController.signal.aborted
          || activeProjectIdRef.current !== id
        ) {
          return;
        }

        setCurrentProject(project);
      } catch (error) {
        if (isRequestCancelledError(error) || abortController.signal.aborted) {
          return;
        }
        console.error('加载项目数据失败:', error);
        setProjectLoadError(error instanceof Error ? error.message : '加载项目数据失败，请稍后重试');
      } finally {
        if (projectLoadAbortRef.current === abortController) {
          projectLoadAbortRef.current = null;
        }
      }
    };

    if (projectId) {
      void loadProjectData(projectId);
    }

    return () => {
      cancelled = true;
      projectLoadAbortRef.current?.abort();
      if (effectProjectId) {
        projectLoadPromises.delete(effectProjectId);
      }
      if (effectProjectId && activeProjectIdRef.current === effectProjectId) {
        invalidateAllProjectCollectionFreshness(effectProjectId);
        clearProjectData();
      }
    };
  }, [projectId, clearProjectData, setCurrentProject]);

  const projectStats = useMemo(() => {
    if (!currentProjectId) {
      return [];
    }

    return [
      {
        label: '大纲',
        value: outlineCount,
        unit: '条',
      },
      {
        label: '目标角色',
        value: currentProjectCharacterCount || null,
        unit: '个',
      },
      {
        label: '目标章数',
        value: currentProjectChapterCount || null,
        unit: '章',
      },
      {
        label: '已写',
        value: currentProjectCurrentWords,
        unit: '字',
      },
    ];
  }, [
    currentProjectChapterCount,
    currentProjectCharacterCount,
    currentProjectCurrentWords,
    currentProjectId,
    outlineCount,
  ]);

  const route = location.pathname.split('/').filter(Boolean).at(-1);
  const selectedKey = route === 'relationships-graph' ? 'relationships' : route;
  const currentPage = WORKSPACE_ITEMS.find(({ key }) => key === selectedKey);

  if (!currentProjectId || currentProjectId !== projectId) {
    if (projectLoadError) {
      return (
        <div style={{ display: 'flex', justifyContent: 'center', alignItems: 'center', minHeight: '100dvh', padding: 24 }}>
          <div style={{ textAlign: 'center', maxWidth: 420 }}>
            <Title level={4}>项目数据加载失败</Title>
            <Text type="secondary">{projectLoadError}</Text>
            <div style={{ marginTop: 24 }}>
              <Button type="primary" onClick={() => navigate('/projects')}>
                返回项目列表
              </Button>
            </div>
          </div>
        </div>
      );
    }

    return (
      <div
        style={{
          display: 'flex',
          justifyContent: 'center',
          alignItems: 'center',
          minHeight: '100dvh',
          padding: 24,
          background: token.colorBgLayout,
        }}
      >
        <div style={{ width: 'min(560px, 100%)' }}>
          <InlineDeferredPanel title="正在打开项目" message="正在加载项目信息和工作区。" />
        </div>
      </div>
    );
  }

  const brand = (
    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 10, color: SHELL_INK }}>
      <BookOutlined style={{ fontSize: 20, color: '#e5a18a' }} />
      <span style={{ font: `600 18px ${designDisplayFont}` }}>{VERSION_INFO.projectName}</span>
    </span>
  );

  const navigation = (
    <>
      <nav aria-label="项目导航" style={{ flex: 1, minHeight: 0, overflowY: 'auto', overflowX: 'hidden' }}>
        <Menu
          theme="dark"
          mode="inline"
          inlineCollapsed={sidebarCollapsed}
          selectedKeys={[currentPage?.key ?? 'world-setting']}
          items={menuItems}
          onClick={() => setDrawerVisible(false)}
          style={{
            width: '100%',
            padding: sidebarCollapsed ? '8px 0' : 8,
            background: 'transparent',
            borderInlineEnd: 0,
          }}
        />
      </nav>
      <div style={{
        display: 'flex',
        flexDirection: 'column',
        gap: 8,
        padding: sidebarCollapsed ? '10px 0' : 12,
        alignItems: sidebarCollapsed ? 'center' : 'stretch',
        borderTop: '1px solid rgba(247, 241, 232, 0.12)',
      }}>
        {sidebarCollapsed ? (
          <Button
            type="text"
            icon={collapsedThemeIcon}
            onClick={cycleThemeMode}
            title={`切换主题（当前${mode === 'light' ? '浅色' : mode === 'dark' ? '深色' : '跟随系统'}）`}
            style={ICON_BUTTON_STYLE}
          />
        ) : (
          <ThemeSwitch size="small" block />
        )}
        {!mobile && (
          <Button
            type="text"
            icon={<ArrowLeftOutlined />}
            onClick={navigateHome}
            aria-label="返回主页"
            title="返回主页"
            style={sidebarCollapsed ? ICON_BUTTON_STYLE : { color: SHELL_INK, height: 36 }}
          >
            {!sidebarCollapsed && '返回主页'}
          </Button>
        )}
      </div>
    </>
  );

  return (
    <Layout hasSider={!mobile} style={{ height: '100dvh', overflow: 'hidden' }}>
      {mobile ? (
        <Drawer
          title={brand}
          placement="left"
          closeIcon={<CloseOutlined style={{ color: SHELL_INK }} />}
          onClose={() => setDrawerVisible(false)}
          open={drawerVisible}
          width={280}
          styles={{
            header: { background: SIDEBAR_BACKGROUND, borderBottom: '1px solid rgba(247, 241, 232, 0.12)' },
            body: { padding: 0, display: 'flex', flexDirection: 'column', background: SIDEBAR_BACKGROUND },
          }}
        >
          {navigation}
        </Drawer>
      ) : (
        <Sider
          collapsed={collapsed}
          trigger={null}
          width={208}
          collapsedWidth={64}
          style={{ background: SIDEBAR_BACKGROUND }}
        >
          <div style={{ height: '100%', display: 'flex', flexDirection: 'column' }}>
            <div style={{
              height: HEADER_HEIGHT,
              flexShrink: 0,
              display: 'flex',
              alignItems: 'center',
              justifyContent: collapsed ? 'center' : 'space-between',
              paddingInline: 12,
              background: '#201b18',
              borderBottom: '1px solid rgba(247, 241, 232, 0.12)',
            }}>
              {!collapsed && brand}
              <Button
                type="text"
                icon={collapsed ? <MenuUnfoldOutlined /> : <MenuFoldOutlined />}
                onClick={() => setCollapsed((value) => !value)}
                aria-label={collapsed ? '展开项目导航' : '收起项目导航'}
                style={ICON_BUTTON_STYLE}
              />
            </div>
            {navigation}
          </div>
        </Sider>
      )}

      <Layout style={{ minWidth: 0, minHeight: 0 }}>
        <Header style={{
          display: 'flex',
          alignItems: 'center',
          height: mobile ? 52 : HEADER_HEIGHT,
          paddingInline: mobile ? 8 : 'clamp(14px, 1.6vw, 28px)',
          gap: mobile ? 4 : 12,
          background: HEADER_BACKGROUND,
          color: SHELL_INK,
          lineHeight: 1.4,
        }}>
          {mobile && (
            <Button
              type="text"
              icon={<MenuUnfoldOutlined />}
              onClick={() => setDrawerVisible(true)}
              aria-label="打开项目导航"
              style={ICON_BUTTON_STYLE}
            />
          )}
          <h1
            title={currentProjectTitle}
            style={{
              flex: 1,
              minWidth: 0,
              margin: 0,
              fontFamily: designDisplayFont,
              fontSize: mobile ? 17 : 'clamp(18px, 1.5vw, 23px)',
              fontWeight: 600,
              color: 'inherit',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
          >
            {currentProjectTitle}
          </h1>
          {!mobile && <ProjectStatsBar projectStats={projectStats} />}
          <Button
            type="text"
            icon={<BarChartOutlined />}
            onClick={() => setRuntimeMetricsVisible(true)}
            aria-label="打开运行指标"
            style={mobile ? ICON_BUTTON_STYLE : { color: SHELL_INK, height: 36, background: 'rgba(255,255,255,0.09)' }}
          >
            {!mobile && '运行指标'}
          </Button>
          {mobile && (
            <Button
              type="text"
              icon={<ArrowLeftOutlined />}
              onClick={navigateHome}
              style={{ color: SHELL_INK, height: 36, paddingInline: 6 }}
            >
              主页
            </Button>
          )}
        </Header>

        <Content style={{ minHeight: 0, display: 'flex', flexDirection: 'column', overflowY: 'auto' }}>
          <div style={{
            flexShrink: 0,
            display: 'flex',
            alignItems: 'center',
            gap: mobile ? 6 : 16,
            flexDirection: mobile ? 'column' : 'row',
            justifyContent: 'space-between',
            padding: mobile ? '8px 12px' : '10px clamp(14px, 1.6vw, 28px)',
            background: '#302724',
            color: SHELL_INK,
          }}>
            {!mobile && <strong style={{ flexShrink: 0 }}>{currentPage?.title}</strong>}
            <ProjectWorkflowStatePanel projectId={projectId} compact={mobile} />
          </div>
          <div
            data-testid="project-page-content"
            aria-label={currentPage?.title}
            role="region"
            style={{
              display: 'flex',
              flexDirection: 'column',
              flex: 1,
              minHeight: 240,
              margin: mobile ? 0 : 'clamp(10px, 1vw, 18px)',
              padding: mobile ? 8 : 'clamp(10px, 1vw, 16px)',
              borderRadius: mobile ? 0 : token.borderRadiusLG,
              background: token.colorBgContainer,
              border: mobile ? undefined : `1px solid ${token.colorBorderSecondary}`,
            }}
          >
            <ProjectPageOutletContainer />
          </div>
        </Content>
      </Layout>

      <Drawer
        title="运行指标"
        placement="right"
        open={runtimeMetricsVisible}
        onClose={() => setRuntimeMetricsVisible(false)}
        width={mobile ? 'calc(100vw - 24px)' : 560}
        destroyOnHidden
      >
        {runtimeMetricsVisible && projectId ? (
          <ProjectRuntimeMetricsPanel projectId={projectId} />
        ) : null}
      </Drawer>
    </Layout>
  );
}
