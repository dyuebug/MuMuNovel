import { useEffect, useState } from 'react';

const INITIAL_COUNT = 6;
const BATCH_SIZE = 8;
const OUTLINE_RENDER_BATCH_DELAY_MS = 120;

/** 首屏只挂载少量大纲。切换项目时即使列表等长，也要清理旧的调度。 */
export function useVisibleOutlineCount(projectId: string | undefined, total: number) {
  const [count, setCount] = useState(INITIAL_COUNT);

  useEffect(() => {
    setCount(Math.min(total, INITIAL_COUNT));
  }, [projectId, total]);

  useEffect(() => {
    if (count >= total) return;
    const expand = () => setCount(previous => Math.min(total, previous + BATCH_SIZE));
    return scheduleOutlineWork(expand, OUTLINE_RENDER_BATCH_DELAY_MS * 4);
  }, [count, projectId, total]);

  return count;
}

/** 返回当前这次调度的清理函数，调用方另行处理已经发出的网络请求。 */
export function scheduleOutlineWork(work: () => void, timeout: number) {
  if (typeof window.requestIdleCallback === 'function') {
    const handle = window.requestIdleCallback(work, { timeout });
    return () => window.cancelIdleCallback?.(handle);
  }
  const timer = window.setTimeout(work, OUTLINE_RENDER_BATCH_DELAY_MS);
  return () => window.clearTimeout(timer);
}
