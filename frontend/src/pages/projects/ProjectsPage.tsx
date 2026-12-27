import ProjectStatsBar from '../../components/ProjectStatsBar';
import { Suspense, lazy, useEffect, useState, useRef, useCallback, useMemo } from 'react';
import { useNavigate, useLocation } from 'react-router-dom';
import { Button, Drawer, Menu, Modal, message, Layout, Tag, theme } from 'antd';
import { CloseOutlined, EditOutlined, BookOutlined, CalendarOutlined, FileTextOutlined, TrophyOutlined, SettingOutlined, UploadOutlined, ApiOutlined, FileSearchOutlined, MenuUnfoldOutlined, MenuFoldOutlined, BulbOutlined, MoonOutlined, DesktopOutlined } from '@ant-design/icons';
import { projectApi } from '../../services/modules/projects';
import { useStore } from '../../store';
import { useProjectCommands } from '../../features/projects/commands';
import { useProjectQueries } from '../../features/projects/queries';
import { eventBus, EventNames } from '../../store/eventBus';
import type { ReactNode } from 'react';
import type { Project } from '../../types';
import InlineDeferredPanel from '../../components/InlineDeferredPanel';
import WorkflowEntryFallback from '../../components/WorkflowEntryFallback';
import UserMenu from '../../components/UserMenu';
import ThemeSwitch from '../../components/ThemeSwitch';
import { useThemeMode } from '../../theme/useThemeMode';
import { designDisplayFont } from '../../theme/themeConfig';
import { getStoredSidebarCollapsed, setStoredSidebarCollapsed } from '../../utils/sidebarState';
import { isProjectWizardIncomplete } from '../../utils/projectWizardState';
import { VERSION_INFO } from '../../config/version';
import { useMobileLayout } from '../../hooks/useMobileLayout';

const LazyChangelogButton = lazy(() => import('./components/ChangelogFloatingButton'));
const LazySettingsPage = lazy(() => import('../settings/SettingsPage'));
const LazyMCPPluginsPage = lazy(() => import('../mcp-plugins/McpPluginsPage'));
const LazyPromptTemplates = lazy(() => import('../prompt-templates/PromptTemplatesPage'));
const LazyBookImport = lazy(() => import('./book-import/BookImport'));
const LazyBookshelfPage = lazy(() => import('./components/Bookshelf'));
const LazyProjectImportModal = lazy(() => import('./components/ProjectImportModal'));
const LazyProjectExportModal = lazy(() => import('./components/ProjectExportModal'));


/**
 * 格式化字数显示
 * @param count 字数
 * @returns 格式化后的字符串，如 "1.2K", "3.5W", "1.2M"
 */
const formatWordCount = (count: number): string => {
  if (count < 1000) {
    return count.toString();
  } else if (count < 10000) {
    // 1K - 9.9K
    return (count / 1000).toFixed(1).replace(/\.0$/, '') + 'K';
  } else if (count < 1000000) {
    // 1W - 99.9W (万)
    return (count / 10000).toFixed(1).replace(/\.0$/, '') + 'W';
  } else {
    // 1M+ (百万)
    return (count / 1000000).toFixed(1).replace(/\.0$/, '') + 'M';
  }
};

type ProjectListView = 'projects' | 'settings' | 'mcp' | 'prompts' | 'book-import';

const ink = '#f7f1e8';
const sidebar = '#1d1916';
const iconStyle = { color: ink, width: 36, height: 36, padding: 0, flexShrink: 0 };
const viewTitles: Record<ProjectListView, string> = {
  projects: '我的书架',
  'book-import': '拆书导入',
  mcp: 'MCP 插件',
  prompts: '提示词管理',
  settings: 'API 设置',
};
const menuItem = (key: ProjectListView, icon: ReactNode) => ({ key, icon, label: viewTitles[key] });
const bookshelf = menuItem('projects', <BookOutlined />);
const tools = [
  menuItem('book-import', <UploadOutlined />),
  menuItem('mcp', <ApiOutlined />),
  menuItem('prompts', <FileSearchOutlined />),
];
const settings = menuItem('settings', <SettingOutlined />);
const groupedMenu = [
  bookshelf,
  { type: 'group' as const, label: '创作工具', children: tools },
  { type: 'group' as const, label: '系统设置', children: [settings] },
];
const flatMenu = [bookshelf, ...tools, settings];

const parseViewFromSearch = (search: string): ProjectListView => {
  const view = new URLSearchParams(search).get('view');
  if (view === 'settings' || view === 'mcp' || view === 'prompts' || view === 'book-import' || view === 'projects') {
    return view;
  }
  return 'projects';
};

export default function ProjectList() {
  const isMobile = useMobileLayout();
  const navigate = useNavigate();
  const location = useLocation();
  const projects = useStore(state => state.projects);
  const loading = useStore(state => state.loading);
  const updateProjectInStore = useStore((state) => state.updateProject);
  const [drawerVisible, setDrawerVisible] = useState(false);
  const [collapsed, setCollapsed] = useState<boolean>(() => getStoredSidebarCollapsed());
  const [modal, contextHolder] = Modal.useModal();
  const [showApiTip, setShowApiTip] = useState(true);
  const [importModalVisible, setImportModalVisible] = useState(false);
  const [exportModalVisible, setExportModalVisible] = useState(false);
  const [selectedFile, setSelectedFile] = useState<File | null>(null);
  const [validationResult, setValidationResult] = useState<any>(null); // eslint-disable-line @typescript-eslint/no-explicit-any
  const [importing, setImporting] = useState(false);
  const [validating, setValidating] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [selectedProjectIds, setSelectedProjectIds] = useState<string[]>([]);
  const [exportOptions, setExportOptions] = useState({
    includeWritingStyles: true,
    includeGenerationHistory: false,
    includeCareers: true,
    includeMemories: false,
    includePlotAnalysis: false,
  });
  const { refreshProjects } = useProjectQueries();
  const { deleteProject } = useProjectCommands();
  const { mode, setMode } = useThemeMode();
  const { token } = theme.useToken();

  const activeView = useMemo<ProjectListView>(() => parseViewFromSearch(location.search), [location.search]);
  const cycleThemeMode = () => {
    const nextMode = mode === 'light' ? 'dark' : mode === 'dark' ? 'system' : 'light';
    setMode(nextMode);
  };
  const collapsedThemeIcon = mode === 'light' ? <BulbOutlined /> : mode === 'dark' ? <MoonOutlined /> : <DesktopOutlined />;

  const changeView = useCallback((view: ProjectListView) => {
    const searchParams = new URLSearchParams(location.search);
    if (view === 'projects') {
      searchParams.delete('view');
    } else {
      searchParams.set('view', view);
    }

    const search = searchParams.toString();
    navigate(
      {
        pathname: location.pathname,
        search: search ? `?${search}` : '',
      },
      { replace: false }
    );
  }, [location.pathname, location.search, navigate]);

  useEffect(() => {
    if (!isMobile) setDrawerVisible(false);
  }, [isMobile]);

  const mountedRef = useRef(true);
  const importRequestIdRef = useRef(0);
  const enterProjectRequestIdRef = useRef(0);
  const exportRequestIdRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      importRequestIdRef.current += 1;
      enterProjectRequestIdRef.current += 1;
      exportRequestIdRef.current += 1;
    };
  }, []);

  const beginImportRequest = useCallback(() => {
    importRequestIdRef.current += 1;
    return importRequestIdRef.current;
  }, []);

  const invalidateImportRequest = useCallback(() => {
    importRequestIdRef.current += 1;
  }, []);

  const isImportRequestActive = useCallback((requestId: number) => {
    return mountedRef.current && importRequestIdRef.current === requestId;
  }, []);

  const beginEnterProjectRequest = useCallback(() => {
    enterProjectRequestIdRef.current += 1;
    return enterProjectRequestIdRef.current;
  }, []);

  const isEnterProjectRequestActive = useCallback((requestId: number) => {
    return mountedRef.current && enterProjectRequestIdRef.current === requestId;
  }, []);

  const beginExportRequest = useCallback(() => {
    exportRequestIdRef.current += 1;
    return exportRequestIdRef.current;
  }, []);

  const invalidateExportRequest = useCallback(() => {
    exportRequestIdRef.current += 1;
  }, []);

  const isExportRequestActive = useCallback((requestId: number) => {
    return mountedRef.current && exportRequestIdRef.current === requestId;
  }, []);

  // 处理切换到 MCP 视图的事件
  const handleSwitchToMcp = useCallback(() => {
    changeView('mcp');
  }, [changeView]);

  useEffect(() => {
    refreshProjects();
    
    // 监听切换到 MCP 视图的事件
    eventBus.on(EventNames.SWITCH_TO_MCP_VIEW, handleSwitchToMcp);
    
    return () => {
      eventBus.off(EventNames.SWITCH_TO_MCP_VIEW, handleSwitchToMcp);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [handleSwitchToMcp]);

  useEffect(() => {
    const handleVisibilityChange = () => {
      if (!document.hidden) {
        refreshProjects();
      }
    };

    document.addEventListener('visibilitychange', handleVisibilityChange);
    return () => {
      document.removeEventListener('visibilitychange', handleVisibilityChange);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    setStoredSidebarCollapsed(collapsed);
  }, [collapsed]);

  const handleDelete = (id: string) => {
    modal.confirm({
      title: '确认删除',
      content: '删除项目将同时删除所有相关数据，此操作不可恢复。确定要删除吗？',
      okText: '确定',
      cancelText: '取消',
      okType: 'danger',
      centered: true,
      ...(isMobile && {
        style: { top: 'auto' }
      }),
      onOk: async () => {
        try {
          await deleteProject(id);
          message.success('项目删除成功');
        } catch {
          message.error('删除项目失败');
        }
      },
    });
  };

  const handleEnterProject = async (project: Project) => {
    const localWizardIncomplete = isProjectWizardIncomplete(project);
    if (!localWizardIncomplete) {
      navigate(`/project/${project.id}`);
      return;
    }

    const requestId = beginEnterProjectRequest();

    try {
      const latestProject = await projectApi.getProject(project.id);
      if (!isEnterProjectRequestActive(requestId)) {
        return;
      }
      updateProjectInStore(project.id, latestProject);

      const latestWizardIncomplete = isProjectWizardIncomplete(latestProject);
      if (latestWizardIncomplete) {
        navigate(`/wizard?project_id=${project.id}`);
        return;
      }
    } catch (error) {
      console.error('检查项目向导状态失败:', error);
    }

    if (!isEnterProjectRequestActive(requestId)) {
      return;
    }
    navigate(`/project/${project.id}`);
  };

  const getStatusTag = (status: string) => {
    const statusConfig: Record<string, { color: string; text: string; icon: ReactNode }> = {
      inspiration: { color: 'cyan', text: '灵感', icon: <BulbOutlined /> },
      foundation: { color: 'blue', text: '基础设定', icon: <CalendarOutlined /> },
      world_building: { color: 'geekblue', text: '世界构建', icon: <BookOutlined /> },
      character_design: { color: 'gold', text: '角色设计', icon: <FileTextOutlined /> },
      outline: { color: 'processing', text: '大纲', icon: <FileSearchOutlined /> },
      writing: { color: 'green', text: '创作', icon: <EditOutlined /> },
      reviewing: { color: 'orange', text: '审校', icon: <FileSearchOutlined /> },
      polishing: { color: 'magenta', text: '润色', icon: <FileTextOutlined /> },
      completed: { color: 'purple', text: '已完结', icon: <TrophyOutlined /> },
      planning: { color: 'blue', text: '基础设定', icon: <CalendarOutlined /> },
      draft: { color: 'blue', text: '基础设定', icon: <CalendarOutlined /> },
      active: { color: 'green', text: '创作', icon: <EditOutlined /> },
      revising: { color: 'orange', text: '审校', icon: <FileSearchOutlined /> },
    };
    const config = statusConfig[status] || statusConfig.foundation;
    return (
      <Tag color={config.color} icon={config.icon} style={{ margin: 0, borderRadius: 4, flexShrink: 0 }}>
        {config.text}
      </Tag>
    );
  };

  // 项目阶段只来自服务端 workflow 状态；字数进度仅作为独立指标展示。
  const getDisplayStatus = (status: string): string => status;

  const getProgress = (current: number, target: number) => {
    if (!target) return 0;
    return Math.min(Math.round((current / target) * 100), 100);
  };

  const getProgressColor = (progress: number) => {
    if (progress >= 80) return token.colorSuccess;
    if (progress >= 50) return token.colorPrimary;
    if (progress >= 20) return token.colorWarning;
    return token.colorError;
  };

  const formatDate = (dateString: string) => {
    const date = new Date(dateString);
    const now = new Date();
    const diff = now.getTime() - date.getTime();
    const days = Math.floor(diff / (1000 * 60 * 60 * 24));

    if (days === 0) return '今天';
    if (days === 1) return '昨天';
    if (days < 7) return `${days}天前`;
    return date.toLocaleDateString('zh-CN');
  };

  const totalWords = projects.reduce((sum, p) => sum + (p.current_words || 0), 0);
  const activeProjects = projects.filter(p => p.status === 'writing').length;
  // 已完结项目数只读取服务端权威 workflow 阶段。
  const completedProjects = projects.filter(p => p.status === 'completed').length;

  const handleFileSelect = async (file: File) => {
    const requestId = beginImportRequest();
    setSelectedFile(file);
    setValidationResult(null);
    try {
      setValidating(true);
      const result = await projectApi.validateImportFile(file);
      if (!isImportRequestActive(requestId)) {
        return false;
      }
      setValidationResult(result);
      if (!result.valid) {
        message.error('文件验证失败');
      }
    } catch (error) {
      if (!isImportRequestActive(requestId)) {
        return false;
      }
      console.error('验证失败:', error);
      message.error('文件验证失败');
    } finally {
      if (isImportRequestActive(requestId)) {
        setValidating(false);
      }
    }
    return false;
  };

  const handleImport = async () => {
    if (!selectedFile || !validationResult?.valid) {
      message.warning('请选择有效的导入文件');
      return;
    }
    const requestId = beginImportRequest();
    try {
      setImporting(true);
      const result = await projectApi.importProject(selectedFile);
      if (!isImportRequestActive(requestId)) {
        return;
      }
      if (result.success) {
        message.success(`项目导入成功！${result.message}`);
        setImportModalVisible(false);
        setSelectedFile(null);
        setValidationResult(null);
        await refreshProjects();
        if (!isImportRequestActive(requestId)) {
          return;
        }
        if (result.project_id) {
          navigate(`/project/${result.project_id}`);
        }
      } else {
        message.error(result.message || '导入失败');
      }
    } catch (error) {
      if (!isImportRequestActive(requestId)) {
        return;
      }
      console.error('导入失败:', error);
      message.error('导入失败，请重试');
    } finally {
      if (isImportRequestActive(requestId)) {
        setImporting(false);
      }
    }
  };

  const handleCloseImportModal = () => {
    invalidateImportRequest();
    setImportModalVisible(false);
    setSelectedFile(null);
    setValidationResult(null);
    setValidating(false);
    setImporting(false);
  };

  const handleOpenExportModal = () => {
    invalidateExportRequest();
    setExportModalVisible(true);
    setSelectedProjectIds([]);
  };

  const exportableProjects = projects;

  const handleCloseExportModal = () => {
    invalidateExportRequest();
    setExportModalVisible(false);
    setSelectedProjectIds([]);
    setExporting(false);
  };

  const handleToggleProject = (projectId: string) => {
    setSelectedProjectIds(prev =>
      prev.includes(projectId)
        ? prev.filter(id => id !== projectId)
        : [...prev, projectId]
    );
  };

  const handleToggleAll = () => {
    if (selectedProjectIds.length === exportableProjects.length) {
      setSelectedProjectIds([]);
    } else {
      setSelectedProjectIds(exportableProjects.map(p => p.id));
    }
  };

  const handleExport = async () => {
    if (selectedProjectIds.length === 0) {
      message.warning('请至少选择一个项目');
      return;
    }
    const requestId = beginExportRequest();
    try {
      setExporting(true);
      if (selectedProjectIds.length === 1) {
        const projectId = selectedProjectIds[0];
        const project = projects.find(p => p.id === projectId);
        await projectApi.exportProjectData(projectId, {
          include_generation_history: exportOptions.includeGenerationHistory,
          include_writing_styles: exportOptions.includeWritingStyles,
          include_careers: exportOptions.includeCareers,
          include_memories: exportOptions.includeMemories,
          include_plot_analysis: exportOptions.includePlotAnalysis
        });
        if (!isExportRequestActive(requestId)) {
          return;
        }
        message.success(`项目 "${project?.title}" 导出成功`);
      } else {
        let successCount = 0;
        let failCount = 0;
        for (const projectId of selectedProjectIds) {
          if (!isExportRequestActive(requestId)) {
            return;
          }
          try {
            await projectApi.exportProjectData(projectId, {
              include_generation_history: exportOptions.includeGenerationHistory,
              include_writing_styles: exportOptions.includeWritingStyles,
              include_careers: exportOptions.includeCareers,
              include_memories: exportOptions.includeMemories,
              include_plot_analysis: exportOptions.includePlotAnalysis
            });
            if (!isExportRequestActive(requestId)) {
              return;
            }
            successCount++;
            await new Promise(resolve => setTimeout(resolve, 500));
            if (!isExportRequestActive(requestId)) {
              return;
            }
          } catch (error) {
            if (!isExportRequestActive(requestId)) {
              return;
            }
            console.error(`导出项目 ${projectId} 失败:`, error);
            failCount++;
          }
        }
        if (!isExportRequestActive(requestId)) {
          return;
        }
        if (failCount === 0) {
          message.success(`成功导出 ${successCount} 个项目`);
        } else {
          message.warning(`导出完成：成功 ${successCount} 个，失败 ${failCount} 个`);
        }
      }
      if (!isExportRequestActive(requestId)) {
        return;
      }
      handleCloseExportModal();
    } catch (error) {
      if (!isExportRequestActive(requestId)) {
        return;
      }
      console.error('导出失败:', error);
      message.error('导出失败，请重试');
    } finally {
      if (isExportRequestActive(requestId)) {
        setExporting(false);
      }
    }
  };

  const compact = !isMobile && collapsed;
  const brand = (
    <span style={{ display: 'flex', alignItems: 'center', gap: 10, color: ink, fontFamily: designDisplayFont, fontSize: 19 }}>
      <BookOutlined />{VERSION_INFO.projectName}
    </span>
  );
  const navigation = (
    <>
      <nav aria-label="工作台导航" style={{ flex: 1, minHeight: 0, overflow: 'auto' }}>
        <Menu
          theme="dark"
          mode="inline"
          inlineCollapsed={compact}
          selectedKeys={[activeView]}
          items={compact ? flatMenu : groupedMenu}
          style={{ background: 'transparent', padding: compact ? '8px 0' : 8, borderInlineEnd: 0, width: '100%' }}
          onClick={({ key }) => {
            changeView(key as ProjectListView);
            setDrawerVisible(false);
          }}
        />
      </nav>
      <div style={{
        display: 'flex', flexDirection: 'column', alignItems: compact ? 'center' : 'stretch',
        gap: 10, padding: compact ? '12px 0' : 12, borderTop: '1px solid rgba(247,241,232,.12)',
      }}>
        {compact ? (
          <Button
            type="text"
            icon={collapsedThemeIcon}
            onClick={cycleThemeMode}
            title={`切换主题（当前${mode === 'light' ? '浅色' : mode === 'dark' ? '深色' : '跟随系统'}）`}
            style={iconStyle}
          />
        ) : <ThemeSwitch size="small" block />}
        <UserMenu compact={compact} showFullInfo={isMobile} />
      </div>
    </>
  );

  return (
    <Layout hasSider={!isMobile} style={{ height: '100dvh', overflow: 'hidden' }}>
      {contextHolder}
      {isMobile ? (
        <Drawer
          title={brand}
          placement="left"
          closeIcon={<CloseOutlined style={{ color: ink }} />}
          onClose={() => setDrawerVisible(false)}
          open={drawerVisible}
          width={280}
          styles={{
            header: { background: sidebar, borderBottom: '1px solid rgba(247,241,232,.12)' },
            body: { padding: 0, display: 'flex', flexDirection: 'column', background: sidebar },
          }}
        >
          {navigation}
        </Drawer>
      ) : (
        <Layout.Sider collapsed={collapsed} trigger={null} width={208} collapsedWidth={64} style={{ background: sidebar }}>
          <div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
            <div style={{
              height: 60, flexShrink: 0, display: 'flex', alignItems: 'center', paddingInline: 12,
              justifyContent: compact ? 'center' : 'space-between', background: '#201b18',
              borderBottom: '1px solid rgba(247,241,232,.12)',
            }}>
              {!compact && brand}
              <Button
                type="text"
                aria-label={compact ? '展开侧栏' : '收起侧栏'}
                icon={compact ? <MenuUnfoldOutlined /> : <MenuFoldOutlined />}
                onClick={() => setCollapsed(!collapsed)}
                style={iconStyle}
              />
            </div>
            {navigation}
          </div>
        </Layout.Sider>
      )}
      <Layout style={{ minWidth: 0 }}>
        <header style={{
          display: 'flex', alignItems: 'center', gap: 12, height: isMobile ? 52 : 60, flexShrink: 0,
          background: 'linear-gradient(115deg, #201b18, #483028)', color: ink, paddingInline: isMobile ? 8 : 24,
        }}>
          {isMobile && (
            <Button
              type="text"
              aria-label="打开导航"
              icon={<MenuUnfoldOutlined />}
              onClick={() => setDrawerVisible(true)}
              style={iconStyle}
            />
          )}
          <h1 style={{
            margin: 0, flex: 1, fontSize: isMobile ? 18 : 22, fontFamily: designDisplayFont,
            color: 'inherit', textAlign: isMobile ? 'center' : 'start',
          }}>
            {viewTitles[activeView]}
          </h1>
          {!isMobile && activeView === 'projects' && projects.length > 0 && (
            <ProjectStatsBar projectStats={[
              { label: '创作中', value: activeProjects, unit: '本' },
              { label: '已完结', value: completedProjects, unit: '本' },
              { label: '总字数', value: totalWords, unit: '字' },
            ]} />
          )}
          <Suspense fallback={<span style={{ width: 40 }} />}>
            <LazyChangelogButton />
          </Suspense>
        </header>
        <main
          key={activeView}
          style={{
            flex: 1, minHeight: 0, overflow: 'auto',
            padding: activeView === 'projects' ? (isMobile ? '16px 16px 104px' : 'clamp(20px, 2vw, 28px) clamp(20px, 2vw, 28px) 88px') : 0,
          }}
        >
          <Suspense fallback={<InlineDeferredPanel title={`正在加载${viewTitles[activeView]}…`} />}>
            {activeView === 'settings' && <LazySettingsPage />}
            {activeView === 'mcp' && <LazyMCPPluginsPage />}
            {activeView === 'prompts' && <LazyPromptTemplates />}
            {activeView === 'book-import' && <LazyBookImport />}
            {activeView === 'projects' && (
              <LazyBookshelfPage
                isMobile={isMobile}
                loading={loading}
                projects={projects}
                showApiTip={showApiTip}
                setShowApiTip={setShowApiTip}
                exportableProjectsCount={exportableProjects.length}
                onOpenImportModal={() => setImportModalVisible(true)}
                onOpenExportModal={handleOpenExportModal}
                onGoSettings={() => changeView('settings')}
                onStartWizard={() => navigate('/wizard')}
                onOpenInspiration={() => navigate('/inspiration')}
                onEnterProject={handleEnterProject}
                onDeleteProject={handleDelete}
                formatWordCount={formatWordCount}
                getProgress={getProgress}
                getProgressColor={getProgressColor}
                getDisplayStatus={getDisplayStatus}
                getStatusTag={getStatusTag}
                formatDate={formatDate}
              />
            )}
          </Suspense>
        </main>
      </Layout>

      {importModalVisible ? (
        <Suspense
          fallback={(
            <WorkflowEntryFallback
              eyebrow="Project Import"
              title="正在整理项目导入工作台"
              message="系统正在恢复文件校验、导入配置与确认入口，原有导入链路和校验状态保持不变。"
              tags={[
                { label: '项目导入', color: 'blue' },
                { label: '文件校验恢复中', color: 'processing' },
                { label: '导入逻辑保持原样', color: 'green' },
              ]}
            />
          )}
        >
          <LazyProjectImportModal
            open={importModalVisible}
            isMobile={isMobile}
            importing={importing}
            validating={validating}
            selectedFile={selectedFile}
            validationResult={validationResult}
            token={token}
            onOk={handleImport}
            onCancel={handleCloseImportModal}
            onFileSelect={handleFileSelect}
            onRemoveFile={() => {
              invalidateImportRequest();
              setSelectedFile(null);
              setValidationResult(null);
              setValidating(false);
            }}
          />
        </Suspense>
      ) : null}

      {exportModalVisible ? (
        <Suspense
          fallback={(
            <WorkflowEntryFallback
              eyebrow="Project Export"
              title="正在整理项目导出工作台"
              message="系统正在恢复项目选择、导出选项与确认入口，原有导出逻辑和选择状态保持不变。"
              tags={[
                { label: '项目导出', color: 'purple' },
                { label: '导出面板恢复中', color: 'processing' },
                { label: '选择逻辑保持原样', color: 'green' },
              ]}
            />
          )}
        >
          <LazyProjectExportModal
            open={exportModalVisible}
            isMobile={isMobile}
            exporting={exporting}
            exportableProjects={exportableProjects}
            selectedProjectIds={selectedProjectIds}
            exportOptions={exportOptions}
            setExportOptions={setExportOptions}
            token={token}
            formatWordCount={formatWordCount}
            renderProjectStatus={(project) =>
              getStatusTag(getDisplayStatus(project.status))
            }
            onOk={handleExport}
            onCancel={handleCloseExportModal}
            onToggleAll={handleToggleAll}
            onToggleProject={handleToggleProject}
          />
        </Suspense>
      ) : null}

    </Layout>
  );
}
