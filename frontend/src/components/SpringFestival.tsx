import { useState, useEffect, useRef, type PointerEvent } from 'react';
import confetti from 'canvas-confetti';
import './SpringFestival.css';

function isSpringFestivalSeason(): boolean {
  // 简单判断：每年1月15日 ~ 3月5日期间显示
  const now = new Date();
  const month = now.getMonth() + 1; // 1-12
  const day = now.getDate();
  return (month === 1 && day >= 15) || month === 2 || (month === 3 && day <= 5);
}

// 飘落装饰物配置
const FALLING_ITEMS = ['🌸', '✨', '🧧', '💮', '🎐', '❄️', '🏮'];
const SPRING_COUPLETS = [
  '新春大吉',
  '恭喜发财',
  '红包拿来',
  '万事如意',
  '阖家欢乐',
  '新春快乐',
  '福星高照',
];

const BUTTON_RADIUS = 22;
const MOTION_QUERY = '(prefers-reduced-motion: reduce)';
const COLORS = ['#c32e22', '#ffda83', '#ef6041', '#f89449'];

interface BtnPosition {
  x: number;
  y: number;
  side: 'left' | 'right';
}

function snapToEdge(side: BtnPosition['side'], y: number): BtnPosition {
  return {
    x: side === 'left' ? BUTTON_RADIUS : window.innerWidth - BUTTON_RADIUS,
    y: Math.max(BUTTON_RADIUS, Math.min(window.innerHeight - BUTTON_RADIUS, y)),
    side,
  };
}

function loadBtnPosition(): BtnPosition {
  try {
    const saved = JSON.parse(localStorage.getItem('sf-btn-position') ?? 'null');
    if (saved && Number.isFinite(saved.y)) {
      return snapToEdge(saved.side === 'left' ? 'left' : 'right', saved.y);
    }
  } catch { /* 保存的位置无效时恢复默认位置 */ }
  return snapToEdge('right', window.innerHeight / 2);
}

function launchFirework(x: number, y: number, particleCount = 24) {
  void confetti({
    particleCount,
    spread: 70,
    origin: { x, y },
    colors: COLORS,
    gravity: 0.9,
    scalar: 0.75,
    ticks: 130,
    disableForReducedMotion: true,
  });
}

// 飘落物只沿两侧出现，避免干扰正文阅读。
function createFallingItem(emoji: string, index: number) {
  const inset = `${Math.random() * 6}%`;
  return {
    emoji,
    style: {
      [index % 2 === 0 ? 'left' : 'right']: inset,
      animationDelay: `${index * 2}s`,
      animationDuration: `${12 + Math.random() * 6}s`,
      fontSize: `${12 + Math.random() * 6}px`,
    },
  };
}

export default function SpringFestival() {
  const [visible, setVisible] = useState(() => {
    const saved = localStorage.getItem('spring-festival-visible');
    return saved === null ? isSpringFestivalSeason() : saved === 'true';
  });
  const [reducedMotion, setReducedMotion] = useState(() => window.matchMedia(MOTION_QUERY).matches);
  const [showBanner, setShowBanner] = useState(true);
  const [coupletIndex, setCoupletIndex] = useState(() => Math.floor(Math.random() * SPRING_COUPLETS.length));
  const [fallingItems] = useState(() => FALLING_ITEMS.map(createFallingItem));
  const [btnPos, setBtnPos] = useState(loadBtnPosition);
  const [dragging, setDragging] = useState(false);
  const dragStart = useRef<{ x: number; y: number; origin: BtnPosition } | null>(null);
  const suppressClick = useRef(false);

  useEffect(() => {
    const media = window.matchMedia(MOTION_QUERY);
    const onChange = () => setReducedMotion(media.matches);
    media.addEventListener('change', onChange);
    return () => media.removeEventListener('change', onChange);
  }, []);

  useEffect(() => {
    if (!visible || !showBanner) return;
    const timer = window.setTimeout(() => setShowBanner(false), 4000);
    return () => window.clearTimeout(timer);
  }, [visible, showBanner]);

  const nextCouplet = () => setCoupletIndex(index => (index + 1) % SPRING_COUPLETS.length);

  useEffect(() => {
    if (!visible || reducedMotion) return;

    const welcome = [0.15, 0.5, 0.85].map((x, index) =>
      window.setTimeout(() => launchFirework(x, 0.3, 32), 1000 + index * 400),
    );
    const fireworks = window.setInterval(() => {
      launchFirework(0.1 + Math.random() * 0.8, 0.2 + Math.random() * 0.4);
    }, 30000);
    const couplets = window.setInterval(nextCouplet, 10000);

    const handlePageClick = (event: MouseEvent) => {
      if (event.detail === 0 || !(event.target instanceof Element)) return;
      if (event.target.closest('button, a, input, textarea, select, [contenteditable], [role="button"], [role="dialog"]')) return;
      launchFirework(event.clientX / window.innerWidth, event.clientY / window.innerHeight, 8);
    };
    window.addEventListener('click', handlePageClick);
    return () => {
      welcome.forEach(timer => window.clearTimeout(timer));
      window.clearInterval(fireworks);
      window.clearInterval(couplets);
      window.removeEventListener('click', handlePageClick);
    };
  }, [visible, reducedMotion]);

  useEffect(() => {
    const handleResize = () => setBtnPos(prev => snapToEdge(prev.side, prev.y));
    window.addEventListener('resize', handleResize);
    return () => window.removeEventListener('resize', handleResize);
  }, []);

  const handleDragStart = (event: PointerEvent<HTMLButtonElement>) => {
    if (!event.isPrimary || event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    dragStart.current = { x: event.clientX, y: event.clientY, origin: btnPos };
    suppressClick.current = false;
  };

  const handleDragMove = (event: PointerEvent<HTMLButtonElement>) => {
    const start = dragStart.current;
    if (!start || !event.isPrimary) return;
    const dx = event.clientX - start.x;
    const dy = event.clientY - start.y;
    if (!suppressClick.current && Math.hypot(dx, dy) <= 5) return;
    suppressClick.current = true;
    setDragging(true);
    const x = start.origin.x + dx;
    const y = start.origin.y + dy;
    setBtnPos({ x, y, side: x < window.innerWidth / 2 ? 'left' : 'right' });
  };

  const handleDragEnd = (event: PointerEvent<HTMLButtonElement>) => {
    if (!event.isPrimary || !dragStart.current) return;
    dragStart.current = null;
    setDragging(false);
    if (!suppressClick.current) return;
    const snapped = snapToEdge(btnPos.side, btnPos.y);
    setBtnPos(snapped);
    localStorage.setItem('sf-btn-position', JSON.stringify(snapped));
  };

  const toggleTitle = visible ? '关闭春节装饰' : '开启春节装饰';
  const couplet = SPRING_COUPLETS[coupletIndex];

  return (
    <>
      <div
        className={`sf-control sf-${btnPos.side}${dragging ? ' sf-dragging' : ''}`}
        style={{ left: btnPos.x - BUTTON_RADIUS, top: btnPos.y - BUTTON_RADIUS }}
      >
        <button
          type="button"
          className="sf-toggle-btn"
          aria-label={toggleTitle}
          title={toggleTitle}
          onPointerDown={handleDragStart}
          onPointerMove={handleDragMove}
          onPointerUp={handleDragEnd}
          onPointerCancel={handleDragEnd}
          onLostPointerCapture={handleDragEnd}
          onClick={event => {
            if (suppressClick.current && event.detail !== 0) return;
            setVisible(!visible);
            setShowBanner(!visible);
            localStorage.setItem('spring-festival-visible', String(!visible));
          }}
        >
          {visible ? '🧨' : '🏮'}
        </button>
        {visible && !dragging && (
          <button
            type="button"
            className={`sf-banner${showBanner ? ' sf-welcome' : ''}`}
            aria-label={`${couplet}，点击切换祝福语`}
            onClick={event => {
              const rect = event.currentTarget.getBoundingClientRect();
              if (!reducedMotion) {
                launchFirework((rect.left + rect.width / 2) / window.innerWidth, btnPos.y / window.innerHeight, 40);
              }
              nextCouplet();
            }}
          >
            {Array.from(couplet, (char, index) => (
              <span key={index} className="sf-lantern">{char}</span>
            ))}
          </button>
        )}
      </div>
      {visible && (
        <>
          {!reducedMotion && (
            <div className="sf-falling-container" aria-hidden="true">
              {fallingItems.map(({ emoji, style }) => (
                <span key={emoji} className="sf-falling-item" style={style}>{emoji}</span>
              ))}
            </div>
          )}
          <div className="sf-top-border" aria-hidden="true" />
        </>
      )}
    </>
  );
}
