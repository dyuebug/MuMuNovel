import { useCallback, useEffect, useRef, useState } from 'react';

interface ChapterSession {
  projectId: string;
  chapterId: string;
}

// 同一章关闭后再打开也属于新会话，旧请求不能操作新表单。
export function useChapterDialogSession(projectId: string | null) {
  const active = useRef<ChapterSession | null>(null);
  const pending = useRef<ChapterSession | null>(null);
  const [session, setSession] = useState<ChapterSession | null>(null);
  const [saving, setSaving] = useState(false);

  const close = useCallback(() => {
    active.current = null;
    setSession(null);
    setSaving(false);
  }, []);

  useEffect(() => {
    close();
    return () => { active.current = null; };
  }, [projectId, close]);

  const open = useCallback((chapterId: string) => {
    if (!projectId) return;
    active.current = { projectId, chapterId };
    setSession(active.current);
    setSaving(false);
  }, [projectId]);

  const save = async (write: (session: ChapterSession, isCurrent: () => boolean) => Promise<void>) => {
    if (!session || session !== active.current || session.projectId !== projectId || pending.current === session) {
      return;
    }
    const isCurrent = () => active.current === session;
    pending.current = session;
    setSaving(true);
    try {
      await write(session, isCurrent);
    } finally {
      if (pending.current === session) pending.current = null;
      if (isCurrent()) setSaving(false);
    }
  };

  return { chapterId: session?.projectId === projectId ? session.chapterId : null, saving, open, close, save };
}
