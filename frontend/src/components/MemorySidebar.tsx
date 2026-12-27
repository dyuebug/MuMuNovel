import { alphaColor } from '../theme/alphaColor';
import React, { useMemo, useEffect, useRef } from 'react';
import { Tag, Empty, theme } from 'antd';
import {
  FireOutlined,
  StarOutlined,
  ThunderboltOutlined,
  UserOutlined,
} from '@ant-design/icons';
import type { MemoryAnnotation } from './AnnotatedText';

interface MemorySidebarProps {
  annotations: MemoryAnnotation[];
  activeAnnotationId?: string;
  onAnnotationClick?: (annotation: MemoryAnnotation) => void;
  scrollToAnnotation?: string;
}

// 类型配置
const TYPE_CONFIG = {
  hook: {
    label: '钩子',
    icon: <FireOutlined />,
  },
  foreshadow: {
    label: '伏笔',
    icon: <StarOutlined />,
  },
  plot_point: {
    label: '情节点',
    icon: <ThunderboltOutlined />,
  },
  character_event: {
    label: '角色事件',
    icon: <UserOutlined />,
  },
};

/**
 * 记忆侧边栏组件
 * 展示章节的所有记忆标注
 */
const MemorySidebar: React.FC<MemorySidebarProps> = ({
  annotations,
  activeAnnotationId,
  onAnnotationClick,
  scrollToAnnotation,
}) => {
  const { token } = theme.useToken();
  const cardRefs = useRef<Record<string, HTMLButtonElement | null>>({});
  const typeColors: Record<keyof typeof TYPE_CONFIG, string> = {
    hook: token.colorError,
    foreshadow: token.colorInfo,
    plot_point: token.colorSuccess,
    character_event: token.colorWarning,
  };

  // 当需要滚动到特定标注卡片时
  useEffect(() => {
    if (!scrollToAnnotation) return;
    const card = cardRefs.current[scrollToAnnotation];
    const group = card?.closest('details');
    if (group) group.open = true;
    card?.scrollIntoView({ behavior: 'smooth', block: 'center' });
  }, [scrollToAnnotation]);
  // 按类型分组
  const groupedAnnotations = useMemo(() => {
    const groups: Record<string, MemoryAnnotation[]> = {
      hook: [],
      foreshadow: [],
      plot_point: [],
      character_event: [],
    };

    annotations.forEach((annotation) => {
      if (groups[annotation.type]) {
        groups[annotation.type].push(annotation);
      }
    });

    // 每组按重要性排序
    Object.keys(groups).forEach((type) => {
      groups[type].sort((a, b) => b.importance - a.importance);
    });

    return groups;
  }, [annotations]);

  // 渲染单个记忆卡片
  const renderMemoryCard = (annotation: MemoryAnnotation) => {
    const color = typeColors[annotation.type];
    const isActive = activeAnnotationId === annotation.id;

    return (
      <button
        type="button"
        key={annotation.id}
        ref={(el) => { cardRefs.current[annotation.id] = el; }}
        onClick={() => onAnnotationClick?.(annotation)}
        aria-pressed={isActive}
        style={{
          display: 'block',
          width: '100%',
          padding: 12,
          marginBottom: 8,
          border: `1px solid ${isActive ? color : token.colorBorderSecondary}`,
          borderInlineStartWidth: 3,
          borderInlineStartColor: color,
          borderRadius: token.borderRadiusLG,
          background: isActive ? alphaColor(color, 0.12) : token.colorBgContainer,
          color: token.colorText,
          textAlign: 'start',
          overflowWrap: 'anywhere',
          font: 'inherit',
          cursor: 'pointer',
        }}
      >
        <span style={{ display: 'flex', gap: 8, alignItems: 'baseline', justifyContent: 'space-between' }}>
          <strong>{annotation.title}</strong>
          <span title="重要性" style={{ flexShrink: 0, color: token.colorTextSecondary, fontVariantNumeric: 'tabular-nums' }}>
            {(annotation.importance * 10).toFixed(1)}
          </span>
        </span>
        <span style={{ display: 'block', marginTop: 6, fontSize: 13, color: token.colorTextSecondary, lineHeight: 1.65 }}>
          {annotation.content.length > 100 ? `${annotation.content.slice(0, 100)}…` : annotation.content}
        </span>
        {annotation.tags?.map((tag, index) => (
          <Tag key={index} style={{ margin: '6px 4px 0 0', maxWidth: '100%', whiteSpace: 'normal' }}>
            {tag}
          </Tag>
        ))}
        {annotation.metadata.strength != null && (
          <span style={{ display: 'block', marginTop: 4, fontSize: 12, color: token.colorTextSecondary }}>
            强度 {annotation.metadata.strength}/10
          </span>
        )}
        {annotation.metadata.foreshadowType && (
          <Tag
            color={annotation.metadata.foreshadowType === 'planted' ? 'blue' : 'green'}
            style={{ marginTop: 4 }}
          >
            {annotation.metadata.foreshadowType === 'planted' ? '已埋下' : '已回收'}
          </Tag>
        )}
      </button>
    );
  };

  if (annotations.length === 0) {
    return (
      <div style={{ padding: 24 }}>
        <Empty description="暂无分析数据" />
      </div>
    );
  }

  return (
    <div style={{ padding: 14 }}>
      <div style={{ color: token.colorTextSecondary, fontSize: 13 }}>
        共 {annotations.length} 条记忆，按重要性排序
      </div>
      {Object.entries(groupedAnnotations).map(([type, items]) => {
        if (!items.length) return null;
        const config = TYPE_CONFIG[type as keyof typeof TYPE_CONFIG];
        return (
          <details key={type} open>
            <summary style={{ cursor: 'pointer', paddingBlock: 12, fontWeight: 600, color: token.colorText }}>
              {config.icon} {config.label} ({items.length})
            </summary>
            {items.map(renderMemoryCard)}
          </details>
        );
      })}
    </div>
  );
};

export default MemorySidebar;
