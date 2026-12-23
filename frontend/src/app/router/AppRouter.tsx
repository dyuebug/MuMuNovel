import { Suspense, lazy } from 'react';
import type { ReactNode } from 'react';
import { Navigate, Route, Routes } from 'react-router-dom';

import ProtectedRoute from '../../components/ProtectedRoute';
import {
  loadCharactersPage,
  loadChapterAnalysisPage,
  loadChaptersPage,
  loadForeshadowsPage,
  loadNovelAutopilotPage,
  loadOutlinePage,
  loadOrganizationsPage,
  loadRelationshipsPage,
  loadCareersPage,
} from '../../routes/projectPageLoaders';
import AppFooterSlot from '../layout/AppFooterSlot';
import RouteFallback from './RouteFallback';
import { withChunkLoadRecovery } from '../../utils/chunkLoadRecovery';

const ProjectList = lazy(withChunkLoadRecovery(() => import('../../pages/projects/ProjectsPage')));
const ProjectWizard = lazy(withChunkLoadRecovery(() => import('../../pages/project-wizard/ProjectWizardPage')));
const Inspiration = lazy(withChunkLoadRecovery(() => import('../../pages/inspiration/InspirationPage')));
const ProjectDetail = lazy(withChunkLoadRecovery(() => import('../../pages/project-detail/ProjectDetailPage')));
const WorldSetting = lazy(withChunkLoadRecovery(() => import('../../pages/world-setting/WorldSettingPage')));
const NovelAutopilot = lazy(loadNovelAutopilotPage);
const Outline = lazy(loadOutlinePage);
const Characters = lazy(loadCharactersPage);
const Careers = lazy(loadCareersPage);
const Relationships = lazy(loadRelationshipsPage);
const RelationshipGraph = lazy(withChunkLoadRecovery(() => import('../../pages/relationship-graph/RelationshipGraphPage')));
const Organizations = lazy(loadOrganizationsPage);
const Chapters = lazy(loadChaptersPage);
const ChapterReader = lazy(withChunkLoadRecovery(() => import('../../pages/chapter-reader/ChapterReaderPage')));
const ChapterAnalysis = lazy(loadChapterAnalysisPage);
const Foreshadows = lazy(loadForeshadowsPage);
const WritingStyles = lazy(withChunkLoadRecovery(() => import('../../pages/writing-styles/WritingStylesPage')));
const PromptWorkshop = lazy(withChunkLoadRecovery(() => import('../../pages/prompt-workshop/PromptWorkshopPage')));
const Settings = lazy(withChunkLoadRecovery(() => import('../../pages/settings/SettingsPage')));
const MCPPlugins = lazy(withChunkLoadRecovery(() => import('../../pages/mcp-plugins/McpPluginsPage')));
const UserManagement = lazy(withChunkLoadRecovery(() => import('../../pages/user-management/UserManagementPage')));
const PromptTemplates = lazy(withChunkLoadRecovery(() => import('../../pages/prompt-templates/PromptTemplatesPage')));
const Login = lazy(withChunkLoadRecovery(() => import('../../pages/login/LoginPage')));
const AuthCallback = lazy(withChunkLoadRecovery(() => import('../../pages/auth-callback/AuthCallbackPage')));

function withSuspense(element: ReactNode) {
  return <Suspense fallback={<RouteFallback />}>{element}</Suspense>;
}

// 首页和 /projects 共享鉴权、懒加载与页脚，保留两个入口各自的查询参数。
const projectsElement = (
  <ProtectedRoute>
    {withSuspense(
      <>
        <ProjectList />
        <AppFooterSlot sidebarWidth={220} />
      </>
    )}
  </ProtectedRoute>
);

export default function AppRouter() {
  return (
    <Routes>
      <Route
        path="/login"
        element={withSuspense(
          <>
            <Login />
            <AppFooterSlot />
          </>
        )}
      />
      <Route path="/auth/callback" element={withSuspense(<AuthCallback />)} />

      <Route path="/" element={projectsElement} />
      <Route path="/projects" element={projectsElement} />
      <Route path="/wizard" element={<ProtectedRoute>{withSuspense(<ProjectWizard />)}</ProtectedRoute>} />
      <Route path="/inspiration" element={<ProtectedRoute>{withSuspense(<Inspiration />)}</ProtectedRoute>} />
      <Route path="/settings" element={<ProtectedRoute>{withSuspense(<Settings />)}</ProtectedRoute>} />
      <Route
        path="/prompt-templates"
        element={
          <ProtectedRoute>
            {withSuspense(
              <>
                <PromptTemplates />
                <AppFooterSlot />
              </>
            )}
          </ProtectedRoute>
        }
      />
      <Route path="/mcp-plugins" element={<ProtectedRoute>{withSuspense(<MCPPlugins />)}</ProtectedRoute>} />
      <Route path="/user-management" element={<ProtectedRoute>{withSuspense(<UserManagement />)}</ProtectedRoute>} />
      <Route
        path="/chapters/:chapterId/reader"
        element={<ProtectedRoute>{withSuspense(<ChapterReader />)}</ProtectedRoute>}
      />

      <Route path="/project/:projectId" element={<ProtectedRoute>{withSuspense(<ProjectDetail />)}</ProtectedRoute>}>
        <Route index element={<Navigate to="world-setting" replace />} />
        <Route path="world-setting" element={withSuspense(<WorldSetting />)} />
        <Route path="autopilot" element={withSuspense(<NovelAutopilot />)} />
        <Route path="careers" element={withSuspense(<Careers />)} />
        <Route path="outline" element={withSuspense(<Outline />)} />
        <Route path="characters" element={withSuspense(<Characters />)} />
        <Route path="relationships" element={withSuspense(<Relationships />)} />
        <Route path="relationships-graph" element={withSuspense(<RelationshipGraph />)} />
        <Route path="organizations" element={withSuspense(<Organizations />)} />
        <Route path="chapters" element={withSuspense(<Chapters />)} />
        <Route path="chapter-analysis" element={withSuspense(<ChapterAnalysis />)} />
        <Route path="foreshadows" element={withSuspense(<Foreshadows />)} />
        <Route path="writing-styles" element={withSuspense(<WritingStyles />)} />
        <Route path="prompt-workshop" element={withSuspense(<PromptWorkshop />)} />
      </Route>
    </Routes>
  );
}
