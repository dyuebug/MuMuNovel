import type { CSSProperties } from 'react';

const promptTemplateBaseShadow = `
  0 18px 32px -24px color-mix(in srgb, var(--ant-color-text) 36%, transparent),
  0 1px 0 color-mix(in srgb, var(--ant-color-white) 42%, transparent) inset
`;

// 书架只为现有项目分配网格位置，不拉伸最后一行的单本作品。
export const bookshelfCardStyles = {
  container: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fill, minmax(min(100%, 272px), 1fr))',
    gap: 16,
  },
  projectCard: {
    minWidth: 0,
    borderRadius: 14,
    overflow: 'hidden',
    borderInlineStartWidth: 5,
  },
  title: {
    display: '-webkit-box',
    WebkitLineClamp: 2,
    WebkitBoxOrient: 'vertical',
    overflow: 'hidden',
    overflowWrap: 'anywhere',
    lineHeight: 1.4,
    fontSize: 20,
    fontWeight: 600,
  },
} satisfies Record<string, CSSProperties>;

// PromptTemplates 页面卡片样式
export const promptTemplateCardStyles = {
  templateCard: {
    height: '100%',
    borderRadius: 14,
    overflow: 'hidden',
    border: '1px solid color-mix(in srgb, var(--ant-color-primary) 10%, var(--ant-color-border) 90%)',
    background: `
      linear-gradient(180deg,
        color-mix(in srgb, var(--ant-color-bg-container) 96%, var(--ant-color-primary) 4%) 0%,
        color-mix(in srgb, var(--ant-color-bg-container) 90%, var(--ant-color-warning) 10%) 100%)
    `,
    boxShadow: promptTemplateBaseShadow,
    transition: 'transform 0.28s cubic-bezier(0.22, 1, 0.36, 1), box-shadow 0.28s cubic-bezier(0.22, 1, 0.36, 1), border-color 0.28s ease',
  } as CSSProperties,
};

export const promptTemplateCardHoverHandlers = {
  onMouseEnter: (e: React.MouseEvent<HTMLDivElement>) => {
    const target = e.currentTarget;
    target.style.transform = 'translateY(-6px)';
    target.style.boxShadow = `
      0 28px 40px -28px color-mix(in srgb, var(--ant-color-text) 54%, transparent),
      0 1px 0 color-mix(in srgb, var(--ant-color-white) 48%, transparent) inset
    `;
    target.style.borderColor = 'color-mix(in srgb, var(--ant-color-primary) 28%, var(--ant-color-border) 72%)';
  },
  onMouseLeave: (e: React.MouseEvent<HTMLDivElement>) => {
    const target = e.currentTarget;
    target.style.transform = 'translateY(0)';
    target.style.boxShadow = promptTemplateBaseShadow;
    target.style.borderColor = 'color-mix(in srgb, var(--ant-color-text) 8%, transparent)';
  },
};

export const promptTemplateGridConfig = {
  xs: 24,
  sm: 12,
  lg: 8,
  xl: 6,
};

// WorldSetting 页面卡片样式
export const worldSettingCardStyles = {
  sectionCard: {
    borderRadius: 18,
    border: '1px solid color-mix(in srgb, var(--ant-color-primary) 10%, var(--ant-color-border) 90%)',
    boxShadow: '0 18px 34px -28px color-mix(in srgb, var(--ant-color-text) 34%, transparent)',
    background: `
      linear-gradient(180deg,
        color-mix(in srgb, var(--ant-color-bg-container) 97%, var(--ant-color-primary) 3%) 0%,
        color-mix(in srgb, var(--ant-color-bg-container) 92%, var(--ant-color-warning) 8%) 100%)
    `,
    transition: 'box-shadow 0.24s ease, border-color 0.24s ease',
  } as CSSProperties,
};

// Characters 页面（CharacterCard + 网格）样式
export const characterCardStyles = {
  characterCard: {
    display: 'flex',
    flexDirection: 'column',
    borderRadius: 18,
    background: `
      linear-gradient(180deg,
        color-mix(in srgb, var(--ant-color-bg-container) 96%, var(--ant-color-primary) 4%) 0%,
        var(--ant-color-bg-container) 100%)
    `,
  } as CSSProperties,

  organizationCard: {
    display: 'flex',
    flexDirection: 'column',
    background: 'color-mix(in srgb, var(--ant-color-bg-layout) 90%, var(--ant-color-primary) 10%)',
    borderRadius: 18,
  } as CSSProperties,

  nameEllipsis: {
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  } as CSSProperties,

  descriptionBlock: {
    marginTop: 12,
    maxHeight: 200,
    overflow: 'hidden',
  } as CSSProperties,
};

export const charactersPageGridConfig = {
  gutter: 0,
  xs: 24,
  sm: 12,
  md: 12,
  lg: 6,
  xl: 6,
  xxl: 5,
};

// 页面通用文本样式（仅用于信息展示，不与卡片结构耦合）
export const commonTextStyles = {
  label: {
    fontSize: 12,
    color: 'color-mix(in srgb, var(--ant-color-text) 55%, transparent)',
  } as CSSProperties,

  value: {
    fontSize: 14,
    color: 'var(--ant-color-text)',
  } as CSSProperties,

  description: {
    fontSize: 12,
    color: 'color-mix(in srgb, var(--ant-color-text) 55%, transparent)',
    lineHeight: 1.6,
  } as CSSProperties,
};

export const gridConfig = promptTemplateGridConfig;

export const cardHoverHandlers = promptTemplateCardHoverHandlers;

export const cardStyles = {
  project: promptTemplateCardStyles.templateCard,
  base: worldSettingCardStyles.sectionCard,
};
