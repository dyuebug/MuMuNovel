import { useEffect, useState } from 'react';

// 和使用 <= 768 的页面布局保持一致。首次渲染直接读取宽度，避免移动端先显示桌面布局。
const matchesMobileLayout = () => window.innerWidth <= 768;

export function useMobileLayout() {
  const [mobile, setMobile] = useState(matchesMobileLayout);
  useEffect(() => {
    const update = () => setMobile(matchesMobileLayout());
    window.addEventListener('resize', update);
    return () => window.removeEventListener('resize', update);
  }, []);
  return mobile;
}
