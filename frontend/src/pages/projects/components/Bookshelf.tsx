import { Alert, Button, Card, Space, Tag, Tooltip, Typography, theme } from 'antd';
import {
  BulbOutlined, CalendarOutlined, DeleteOutlined, DownloadOutlined, RocketOutlined, UploadOutlined,
} from '@ant-design/icons';
import type { ReactNode } from 'react';
import { bookshelfCardStyles } from '../../../components/CardStyles';
import InlineDeferredPanel from '../../../components/InlineDeferredPanel';
import { alphaColor } from '../../../theme/alphaColor';
import { designDisplayFont } from '../../../theme/themeConfig';
import type { Project } from '../../../types';
import { isProjectWizardIncomplete } from '../../../utils/projectWizardState';

interface BookshelfPageProps {
  isMobile: boolean;
  loading: boolean;
  projects: Project[];
  showApiTip: boolean;
  setShowApiTip: (show: boolean) => void;
  exportableProjectsCount: number;
  onOpenImportModal: () => void;
  onOpenExportModal: () => void;
  onGoSettings: () => void;
  onStartWizard: () => void;
  onOpenInspiration: () => void;
  onEnterProject: (project: Project) => void;
  onDeleteProject: (projectId: string) => void;
  formatWordCount: (count: number) => string;
  getProgress: (current: number, target: number) => number;
  getProgressColor: (progress: number) => string;
  getDisplayStatus: (status: string) => string;
  getStatusTag: (status: string) => ReactNode;
  formatDate: (dateString: string) => string;
}

function BooksIllustration({ mobile }: { mobile: boolean }) {
  return (
    <svg
      viewBox="0 0 320 220"
      aria-hidden="true"
      style={{ width: mobile ? 158 : '34%', maxWidth: 320, flexShrink: 0 }}
    >
      <circle cx="160" cy="112" r="100" fill="currentColor" opacity=".08" />
      <ellipse cx="160" cy="195" rx="128" ry="8" fill="currentColor" opacity=".13" />
      <g stroke="#553d30" strokeWidth="2.4" strokeLinejoin="round" strokeLinecap="round">
        <path d="M62 151h207v43H62c-25 0-25-43 0-43Z" fill="#53766b" />
        <path d="M87 157h179q-6 15 0 31H87c-17 0-17-31 0-31Z" fill="#fff4d9" />
        <path d="M95 166h153m-151 9h70m30 5h59" stroke="#d6ba91" strokeWidth="1.5" />
        <path d="M62 157v31m7-31v31" stroke="#eac981" />
        <path d="M68 114h173c24 0 24 37 0 37H68Z" fill="#b25740" />
        <path d="M71 119h149c17 0 17 26 0 26H71q7-13 0-26Z" fill="#ffebc5" />
        <path d="M84 127h111m-97 10h116" stroke="#d6ba91" strokeWidth="1.5" />
        <path d="M110 127h17v39l-8-7-9 7Z" fill="#e8ac49" />
        <path d="M45 40q70-9 112 29 42-38 112-29l-19 68q-55-11-93 12-44-23-94-12Z" fill="#b25740" />
        <path d="M157 114q-40-29-88-13L48 32q61-12 109 34Z" fill="#ffefcf" />
        <path d="M157 114q41-29 87-13l21-69q-60-12-108 34Z" fill="#fff8e8" />
        <path d="M72 50q38 0 67 22M78 65q30 0 61 20m36-12q27-22 65-22m-65 35q27-19 46-18" stroke="#c7a47d" />
      </g>
      <path d="M35 79q1 12 11 13-10 1-11 13-2-12-12-13 10-1 12-13m246-72q1 15 15 16-14 2-15 16-2-14-15-16 13-1 15-16m-3 106q1 10 10 11-9 2-10 11-1-9-10-11 9-1 10-11" fill="#d89b41" />
    </svg>
  );
}

export default function BookshelfPage({
  isMobile,
  loading,
  projects,
  showApiTip,
  setShowApiTip,
  exportableProjectsCount,
  onOpenImportModal,
  onOpenExportModal,
  onGoSettings,
  onStartWizard,
  onOpenInspiration,
  onEnterProject,
  onDeleteProject,
  formatWordCount,
  getProgress,
  getProgressColor,
  getDisplayStatus,
  getStatusTag,
  formatDate,
}: BookshelfPageProps) {
  const { token } = theme.useToken();
  const empty = projects.length === 0 && !loading;
  const gap = isMobile ? 12 : 18;
  const spineColors = [token.colorPrimary, token.colorSuccess, token.colorWarning, token.colorInfo];
  const actionGroupStyle = {
    display: 'grid',
    gridTemplateColumns: 'repeat(2, minmax(0, 1fr))',
    width: isMobile ? '100%' : undefined,
    gap: 8,
  };
  const actions = (
    <div
      data-type="new-project"
      data-card-style="bookshelf-book"
      data-book-kind="new"
      style={{
        display: 'flex',
        flexDirection: empty ? 'column' : 'row',
        justifyContent: 'space-between',
        alignItems: isMobile && empty ? 'center' : 'flex-start',
        flexWrap: 'wrap',
        gap: 10,
      }}
    >
      {!loading && (
        <div style={actionGroupStyle}>
          <Button type="primary" icon={<RocketOutlined />} onClick={onStartWizard}>快速开始</Button>
          <Button icon={<BulbOutlined />} onClick={onOpenInspiration}>灵感模式</Button>
        </div>
      )}
      <div style={actionGroupStyle}>
        <Button type={empty ? 'text' : 'default'} icon={<UploadOutlined />} onClick={onOpenImportModal}>
          导入项目
        </Button>
        <Button
          type={empty ? 'text' : 'default'}
          icon={<DownloadOutlined />}
          onClick={onOpenExportModal}
          disabled={exportableProjectsCount === 0}
        >
          导出项目
        </Button>
      </div>
    </div>
  );

  return (
    <div style={{ display: 'grid', gridTemplateColumns: 'minmax(0, 1fr)', gap, maxWidth: empty ? 1040 : undefined, margin: '0 auto' }}>
      {empty ? (
        <section
          style={{
            display: 'flex',
            flexDirection: isMobile ? 'column-reverse' : 'row',
            alignItems: 'center',
            justifyContent: isMobile ? 'center' : 'space-between',
            gap: isMobile ? 12 : 24,
            padding: isMobile ? '20px 12px' : 'clamp(28px, 5vw, 68px)',
            marginTop: isMobile ? 0 : 'clamp(0px, 8vh - 40px, 60px)',
            minHeight: isMobile ? undefined : 'clamp(300px, 44vh, 440px)',
            borderRadius: 18,
            border: `1px solid ${token.colorBorderSecondary}`,
            background: `linear-gradient(115deg, ${token.colorBgContainer}, color-mix(in srgb, ${token.colorBgContainer} 90%, ${token.colorWarning}))`,
            color: token.colorPrimary,
            textAlign: isMobile ? 'center' : 'left',
          }}
        >
          <div style={{ minWidth: 0, width: isMobile ? '100%' : undefined }}>
            <h2 style={{ margin: 0, fontFamily: designDisplayFont, fontSize: isMobile ? 23 : 'clamp(24px, 2.4vw, 34px)', color: token.colorText }}>
              开始你的第一部作品
            </h2>
            <p style={{ margin: '10px 0 22px', color: token.colorTextSecondary, lineHeight: 1.8, fontSize: 14 }}>
              从已有构思开始，或在灵感模式中探索新题材。
            </p>
            {actions}
          </div>
          <BooksIllustration mobile={isMobile} />
        </section>
      ) : actions}

      {showApiTip && empty && (
        <Alert
          message={isMobile ? '开始创作前，请先配置 AI 接口。' : '开始创作前，请先配置 AI 接口（支持 OpenAI / Anthropic）。'}
          action={<Button type="link" onClick={onGoSettings}>去配置</Button>}
          type="info"
          showIcon={!isMobile}
          closable
          onClose={() => setShowApiTip(false)}
          style={{ borderRadius: 12, padding: isMobile ? '8px 12px' : '8px 16px' }}
        />
      )}

      {loading ? (
        <InlineDeferredPanel title="正在加载书架" message="正在读取项目列表" />
      ) : !empty && (
        <div style={bookshelfCardStyles.container}>
          {projects.map((project, index) => {
            const current = project.current_words || 0;
            const target = project.target_words || 0;
            const progress = getProgress(current, target);
            const status = getDisplayStatus(project.status);
            const incomplete = isProjectWizardIncomplete(project);
            const tags = project.genre?.split(/[,、，]/).map(tag => tag.trim()).filter(Boolean) ?? [];
            const spine = status === 'completed' ? token.colorSuccess : spineColors[index % spineColors.length];

            return (
              <Card
                key={project.id}
                hoverable
                style={{ ...bookshelfCardStyles.projectCard, borderInlineStartColor: spine }}
                styles={{ body: { display: 'flex', flexDirection: 'column', height: '100%', gap: 12, padding: isMobile ? 16 : 20 } }}
                onClick={() => onEnterProject(project)}
                data-card-style="bookshelf-book"
                data-book-kind="project"
              >
                <div style={{ display: 'flex', gap: 10, alignItems: 'flex-start', justifyContent: 'space-between' }}>
                  <Tooltip title={project.title}>
                    <button
                      type="button"
                      style={{
                        ...bookshelfCardStyles.title,
                        fontFamily: designDisplayFont,
                        minWidth: 0,
                        border: 0,
                        padding: 0,
                        background: 'transparent',
                        color: token.colorText,
                        textAlign: 'left',
                        cursor: 'pointer',
                      }}
                    >
                      {project.title}
                    </button>
                  </Tooltip>
                  {incomplete ? <Tag color="gold" style={{ margin: 0 }}>待完善</Tag> : getStatusTag(status)}
                </div>
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  {(tags.length ? tags.slice(0, 3) : ['未分类']).map((tag, tagIndex) => (
                    <Tag key={tagIndex} title={tag} style={{ margin: 0, maxWidth: '100%', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                      {tag}
                    </Tag>
                  ))}
                </div>
                <Typography.Paragraph
                  ellipsis={{ rows: 3 }}
                  style={{ color: token.colorTextSecondary, margin: 0, lineHeight: 1.7, overflowWrap: 'anywhere' }}
                >
                  {project.description || '暂无描述'}
                </Typography.Paragraph>
                <div style={{ marginTop: 'auto' }}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8, fontSize: 13, color: token.colorTextSecondary }}>
                    <span>
                      已写 <strong style={{ color: token.colorText }}>{formatWordCount(current)}</strong>
                      {' / '}目标 {formatWordCount(target)} 字
                    </span>
                    <strong>{progress}%</strong>
                  </div>
                  <div
                    role="progressbar"
                    aria-label="完成进度"
                    aria-valuenow={progress}
                    style={{ marginTop: 8, borderRadius: 3, overflow: 'hidden', background: token.colorFillSecondary }}
                  >
                    <div style={{ width: `${progress}%`, height: 5, background: getProgressColor(progress) }} />
                  </div>
                </div>
                <div style={{
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  borderTop: `1px solid ${alphaColor(token.colorText, 0.08)}`,
                  paddingTop: 8,
                  color: token.colorTextSecondary,
                  fontSize: 12,
                }}>
                  <Space size={6}><CalendarOutlined />{formatDate(project.updated_at)}更新</Space>
                  <Button
                    type="text"
                    size="small"
                    danger
                    aria-label={`删除项目 ${project.title}`}
                    icon={<DeleteOutlined />}
                    onClick={event => {
                      event.stopPropagation();
                      onDeleteProject(project.id);
                    }}
                  />
                </div>
              </Card>
            );
          })}
        </div>
      )}
    </div>
  );
}
