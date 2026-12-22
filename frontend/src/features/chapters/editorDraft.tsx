import { Modal, message } from 'antd';
import type { FormInstance } from 'antd';
import type { Chapter, ChapterUpdate } from '../../types';

const key = (chapter: Chapter) => 'mumu:chapter-draft:' + chapter.project_id + ':' + chapter.id;
type Draft = Required<Pick<ChapterUpdate, 'title' | 'content' | 'expected_revision'>>;

export function restoreDraft(chapter: Chapter): Draft | undefined {
  try {
    const raw = sessionStorage.getItem(key(chapter));
    if (!raw) return;
    const draft = JSON.parse(raw);
    if (typeof draft?.title !== 'string' || typeof draft.content !== 'string' ||
        typeof draft.expected_revision !== 'string' || !draft.expected_revision) return;
    if (draft.title === chapter.title && draft.content === (chapter.content ?? '')) {
      clearDraft(chapter);
      return;
    }
    message.warning('已恢复此标签页未保存的草稿。保存时会检查服务器版本。');
    return draft;
  } catch {
    message.warning('无法读取本地草稿，请在离开前保存。');
  }
}

export function keepDraft(chapter: Chapter, form: FormInstance<ChapterUpdate>) {
  const { title, content, expected_revision } = form.getFieldsValue(true);
  try {
    if (expected_revision) sessionStorage.setItem(key(chapter), JSON.stringify({ title, content, expected_revision }));
  } catch {
    message.warning({ key: 'draft-storage', content: '本地草稿存储不可用，请在离开前保存。' });
  }
}

export function clearDraft(chapter: Chapter) {
  try {
    sessionStorage.removeItem(key(chapter));
  } catch {
    message.warning('无法清理本地草稿。');
  }
}

export function compareDraft(latest: Chapter, form: FormInstance<ChapterUpdate>, current: () => boolean) {
  const draft = form.getFieldsValue(true);
  const copies = [
    { label: '本地草稿', title: draft.title, content: draft.content },
    { label: '服务器最新版', title: latest.title, content: latest.content },
  ];
  Modal.confirm({
    title: '章节已被修改，本次保存未覆盖服务器正文',
    width: 840,
    content: <>
      <p>请比对两份正文。继续合并会保留草稿，以服务器最新版为基准。请手动合并后再保存。</p>
      <div style={{ display: 'grid', gap: 16, gridTemplateColumns: 'repeat(auto-fit, minmax(min(240px, 100%), 1fr))' }}>
        {copies.map(copy => <section key={copy.label} style={{ minWidth: 0 }}>
          <strong>{copy.label}</strong>
          <p style={{ overflowWrap: 'anywhere' }}>{copy.title}</p>
          <div style={{ maxHeight: '32vh', overflow: 'auto', whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' }}>
            {copy.content}
          </div>
        </section>)}
      </div>
    </>,
    okText: '保留草稿，继续合并',
    cancelText: '返回草稿',
    onOk: () => {
      if (!current() || !latest.revision) return;
      form.setFieldsValue({ expected_revision: latest.revision });
      keepDraft(latest, form);
    },
  });
}
