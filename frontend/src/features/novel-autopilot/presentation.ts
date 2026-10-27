import type {
  NovelAutopilotExecutionScope,
  NovelAutopilotHumanGateMode,
  NovelAutopilotPhase,
  NovelAutopilotRunStatus,
  NovelAutopilotStepType,
} from './types';

export const NOVEL_AUTOPILOT_RUN_STATUS_META: Record<
  NovelAutopilotRunStatus,
  { label: string; color: string }
> = {
  queued: { label: '排队中', color: 'default' },
  running: { label: '运行中', color: 'processing' },
  waiting_human: { label: '等待人工决定', color: 'warning' },
  paused: { label: '已暂停', color: 'gold' },
  completed: { label: '已完成', color: 'success' },
  failed: { label: '失败', color: 'error' },
  cancelled: { label: '已取消', color: 'default' },
};

export const NOVEL_AUTOPILOT_PHASE_LABELS: Record<NovelAutopilotPhase, string> = {
  validate: '前置校验',
  foundation: '基础设定',
  world_building: '世界观',
  career_design: '职业设计',
  character_design: '角色设计',
  organization_design: '组织设计',
  outline: '大纲生成',
  chapter_loop: '逐章生成与质量闭环',
  book_review: '全书审查',
  book_polish: '全书润色',
  export: '真实导出',
  completed: '完成',
};

export const NOVEL_AUTOPILOT_EXECUTION_SCOPE_LABELS: Record<
  NovelAutopilotExecutionScope,
  string
> = {
  planning_only: '仅完成设定与大纲',
  next_n_chapters: '只生成接下来 N 章',
  continue_from_current: '从当前进度续写',
  complete_book: '完整生成整本小说',
};

export const NOVEL_AUTOPILOT_HUMAN_GATE_LABELS: Record<
  NovelAutopilotHumanGateMode,
  string
> = {
  fully_automatic: '全自动',
  high_risk_only: '仅高风险时确认',
  every_n_chapters: '每 N 章确认',
  every_volume: '每卷确认',
  every_chapter: '每章确认',
};

export const NOVEL_AUTOPILOT_EXPORT_FORMAT_LABELS = {
  txt: 'TXT',
  markdown: 'Markdown',
  docx: 'DOCX',
} as const;

export const NOVEL_AUTOPILOT_STEP_LABELS: Record<NovelAutopilotStepType, string> = {
  validate: '前置校验',
  foundation: '基础设定',
  world_building: '世界观生成',
  career_design: '职业生成',
  character_design: '角色生成',
  organization_design: '组织生成',
  outline: '大纲生成',
  outline_expand: '一纲多章展开',
  chapter_generate: '章节生成',
  chapter_analyze: '章节分析',
  chapter_repair: '章节返修',
  book_review: '全书审查',
  book_polish: '章节润色',
  export: '项目导出',
};

export const formatNovelAutopilotTimestamp = (value: string | null): string => {
  if (!value) {
    return '—';
  }
  const timestamp = new Date(value);
  return Number.isNaN(timestamp.getTime()) ? value : timestamp.toLocaleString('zh-CN');
};
