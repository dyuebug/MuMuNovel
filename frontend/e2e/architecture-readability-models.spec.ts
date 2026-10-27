import { expect, test } from '@playwright/test';

import {
  areWritingStylesEqual,
  normalizeWritingStyleOptions,
} from '../src/features/chapters/writingStyleOptions';
import {
  areSameStringArray,
  clampPreviewText,
  formatInspirationPrompt,
  getInspirationTaskStep,
  normalizeInspirationOptionResponse,
  normalizeInspirationQuickGenerateResponse,
  toStringArray,
} from '../src/features/inspiration/viewModel';
import {
  selectActiveOutlineExpandTask,
  selectActiveOutlineGenerateTask,
  selectHasActiveOutlineExpandTask,
  selectHasActiveOutlineGenerateTask,
  selectOutlineGenerateRefreshTaskSignature,
  selectOutlineReplayTaskSignature,
} from '../src/features/outlines/taskSelectors';
import {
  appendWizardHeartbeatHint,
  buildGenerationSignature,
  isMissingBackgroundTask,
  type GenerationConfig,
} from '../src/features/projects/wizard/generationModel';
import type { BackgroundTaskStatus } from '../src/services/modules/backgroundTaskTypes';
import type { TrackedBackgroundTask } from '../src/store/backgroundTaskModel';
import type { WritingStyle } from '../src/types';

const writingStyle = (id: number, name = `Style ${id}`): WritingStyle => ({
  id,
  user_id: null,
  name,
  style_type: 'preset',
  prompt_content: `${name} prompt`,
  is_default: false,
  order_index: id,
  created_at: '2026-10-27T00:00:00Z',
  updated_at: '2026-10-27T00:00:00Z',
});

const apiTask = (overrides: Partial<BackgroundTaskStatus> = {}): BackgroundTaskStatus => ({
  task_id: 'task-1',
  task_type: 'inspiration_generate_options',
  project_id: 'project-1',
  status: 'running',
  progress: 50,
  message: '生成中',
  ...overrides,
});

const trackedTask = (
  taskId: string,
  overrides: Partial<TrackedBackgroundTask> = {},
): TrackedBackgroundTask => ({
  taskId,
  taskType: 'outline_generate',
  projectId: 'project-1',
  status: 'running',
  progress: 50,
  message: '生成中',
  createdAt: 1,
  updatedAt: 10,
  ...overrides,
});

const taskMap = (...tasks: TrackedBackgroundTask[]): Record<string, TrackedBackgroundTask> => (
  Object.fromEntries(tasks.map((task) => [task.taskId, task]))
);

const generationConfig = (): GenerationConfig => ({
  title: '远山',
  description: '寻找消失的城市',
  theme: '成长',
  genre: ['奇幻', '冒险'],
  narrative_perspective: '第三人称',
  target_words: 100000,
  chapter_count: 20,
  character_count: 5,
});

test.describe('writing style options model', () => {
  test('keeps the first finite ID in original order without mutating input', () => {
    const first = writingStyle(2);
    const second = writingStyle(1);
    const duplicate = writingStyle(2, 'Duplicate');
    const input = [first, writingStyle(Number.NaN), second, duplicate, writingStyle(Infinity)];
    const original = [...input];

    const result = normalizeWritingStyleOptions(input);

    expect(result).toEqual([first, second]);
    expect(result[0]).toBe(first);
    expect(result[1]).toBe(second);
    expect(input).toEqual(original);
    expect(result).not.toBe(input);
  });

  test('compares only option display and freshness fields', () => {
    const original = writingStyle(1);
    expect(areWritingStylesEqual([original], [{ ...original }])).toBe(true);
    expect(areWritingStylesEqual([original], [{ ...original, prompt_content: 'New prompt' }])).toBe(true);

    const changes: Partial<WritingStyle>[] = [
      { id: 2 },
      { name: 'Renamed' },
      { is_default: true },
      { updated_at: '2026-10-28T00:00:00Z' },
    ];
    for (const change of changes) {
      expect(areWritingStylesEqual([original], [{ ...original, ...change }])).toBe(false);
    }
    expect(areWritingStylesEqual([original], [])).toBe(false);
    expect(areWritingStylesEqual([original, writingStyle(2)], [writingStyle(2), original])).toBe(false);
    expect(areWritingStylesEqual([], [])).toBe(true);
  });
});

test.describe('inspiration view model', () => {
  test('normalizes legacy strings and typed arrays without retaining invalid values', () => {
    expect(toStringArray(' 奇幻、 冒险,\n 成长 ')).toEqual(['奇幻', '冒险', '成长']);
    expect(toStringArray([' 奇幻 ', null, 42, '', '冒险'])).toEqual(['奇幻', '冒险']);
    expect(toStringArray({ options: ['奇幻'] })).toEqual([]);
  });

  test('rejects non-object responses and sanitizes optional response fields', () => {
    for (const value of [null, undefined, [], 42, 'invalid']) {
      expect(normalizeInspirationOptionResponse(value)).toBeNull();
      expect(normalizeInspirationQuickGenerateResponse(value)).toBeNull();
    }

    expect(normalizeInspirationOptionResponse({
      prompt: 42,
      options: ' 选项一、选项二 ',
      error: false,
      research_query: null,
      research_status: 'future-status',
      research_assets: [null, [], 'invalid', { title: 42, source: true }, {
        title: '资料', source: 'https://example.test', summary: '摘要',
      }],
    })).toEqual({
      prompt: undefined,
      options: ['选项一', '选项二'],
      error: undefined,
      research_query: undefined,
      research_status: undefined,
      session_context: undefined,
      research_assets: [
        { title: '', source: undefined, summary: undefined },
        { title: '资料', source: 'https://example.test', summary: '摘要' },
      ],
    });
  });

  test('normalizes returned session context and retains the latest twelve preferences', () => {
    const response = normalizeInspirationOptionResponse({
      options: [],
      session_context: {
        initial_idea: '种子',
        title: 42,
        preferences: [null, ' ', ...Array.from({ length: 13 }, (_, index) => ` 偏好 ${index} `)],
        unexpected: 'ignore',
      },
    });

    expect(response?.session_context).toEqual({
      initial_idea: '种子',
      title: undefined,
      description: undefined,
      theme: undefined,
      preferences: Array.from({ length: 12 }, (_, index) => `偏好 ${index + 1}`),
    });
  });

  test('defaults malformed quick generation fields while preserving valid text', () => {
    expect(normalizeInspirationQuickGenerateResponse({
      title: '远山', description: null, theme: 42, genre: '奇幻、冒险', narrative_perspective: false,
    })).toEqual({
      title: '远山',
      description: '',
      theme: '',
      genre: ['奇幻', '冒险'],
      narrative_perspective: '',
      session_context: undefined,
      error: undefined,
    });
  });

  test('uses a valid checkpoint step before the fallback request', () => {
    const fallback = { step: 'theme' as const, context: { initial_idea: '种子' } };
    expect(getInspirationTaskStep(apiTask({ checkpoint: { inspiration_step: 'title' } }), fallback)).toBe('title');
    expect(getInspirationTaskStep(apiTask({ checkpoint: { inspiration_step: 'confirm' } }), fallback)).toBe('theme');
    expect(getInspirationTaskStep(apiTask({ checkpoint: { inspiration_step: 'confirm' } }))).toBeNull();
    expect(getInspirationTaskStep(apiTask(), null)).toBeNull();
  });

  test('only claims research usage when used status has a named asset', () => {
    expect(formatInspirationPrompt('默认提示', {
      prompt: ' 提示 ', options: [], research_status: 'used', research_query: '城市',
      research_assets: [{ title: '历史资料' }, { title: '', source: '来源' }, { title: '第三份' }],
    })).toBe('提示\n\n已结合联网检索：城市\n参考资料：历史资料 / 来源');

    const cached = formatInspirationPrompt('默认提示', {
      options: [], research_status: 'not_performed', research_query: '城市',
      research_assets: [{ title: '历史资料' }],
    });
    expect(cached).toContain('本轮未执行联网检索');
    expect(cached).toContain('缓存资料：历史资料');
    expect(cached).not.toContain('已结合联网检索');
    expect(formatInspirationPrompt('默认提示', {
      options: [], research_status: 'used', research_query: '城市', research_assets: [{ title: ' ' }],
    })).not.toContain('已结合联网检索');
    expect(formatInspirationPrompt('默认提示', {
      options: [], research_status: 'failed', research_query: '城市',
    })).toContain('本轮联网检索失败，未使用检索资料。');
    expect(formatInspirationPrompt('默认提示', { options: [], prompt: ' ' })).toBe('默认提示');
  });

  test('compares option order and trims preview text deterministically', () => {
    expect(areSameStringArray(undefined, [])).toBe(true);
    expect(areSameStringArray(['一', '二'], ['一', '二'])).toBe(true);
    expect(areSameStringArray(['一', '二'], ['二', '一'])).toBe(false);
    expect(clampPreviewText(' ', '暂无')).toBe('暂无');
    expect(clampPreviewText(undefined, '暂无')).toBe('暂无');
    expect(clampPreviewText('  远山与城市  ', '暂无', 3)).toBe('远山与...');
    expect(clampPreviewText('  远山  ', '暂无', 3)).toBe('远山');
  });
});

test.describe('wizard generation model', () => {
  test('appends a heartbeat hint once and supplies a message for blank input', () => {
    expect(appendWizardHeartbeatHint(' ')).toBe('AI 正在处理中（连接保持中）');
    expect(appendWizardHeartbeatHint('  生成中  ')).toBe('生成中（连接保持中）');
    expect(appendWizardHeartbeatHint(appendWizardHeartbeatHint('生成中'))).toBe('生成中（连接保持中）');
  });

  test('distinguishes missing tasks from recoverable failed or cancelled tasks', () => {
    expect(isMissingBackgroundTask()).toBe(true);
    expect(isMissingBackgroundTask(null)).toBe(true);
    expect(isMissingBackgroundTask(apiTask({ task_type: 'unknown' }))).toBe(true);
    expect(isMissingBackgroundTask(apiTask({ error: 'task_missing' }))).toBe(true);
    for (const message of ['任务不存在', 'Task not found']) {
      expect(isMissingBackgroundTask(apiTask({ status: 'cancelled', message }))).toBe(true);
    }
    expect(isMissingBackgroundTask(apiTask({ status: 'failed', message: 'Task not found' }))).toBe(false);
    expect(isMissingBackgroundTask(apiTask({ status: 'cancelled', message: '用户取消' }))).toBe(false);
    expect(isMissingBackgroundTask(apiTask({ status: 'failed', error: 'network_error' }))).toBe(false);
  });

  test('normalizes genre representation and includes resume identity in the signature', () => {
    const config = generationConfig();
    expect(buildGenerationSignature(config)).toBe(buildGenerationSignature({ ...config, genre: '奇幻|冒险' }));
    expect(buildGenerationSignature(config, 'resume-project')).not.toBe(buildGenerationSignature(config));
    const changes: Partial<GenerationConfig>[] = [
      { title: '近海' }, { description: '另一座城市' }, { theme: '友情' }, { genre: ['科幻'] },
      { target_words: 200000 }, { chapter_count: 30 }, { character_count: 6 },
    ];
    for (const change of changes) {
      expect(buildGenerationSignature({ ...config, ...change })).not.toBe(buildGenerationSignature(config));
    }
  });
});

test.describe('outline task selectors', () => {
  test('selects the latest active generate task within the current project', () => {
    const expected = trackedTask('newest', { updatedAt: 20, status: 'pending' });
    const tasks = taskMap(
      trackedTask('older'),
      expected,
      trackedTask('completed', { status: 'completed', updatedAt: 100 }),
      trackedTask('failed', { status: 'failed', updatedAt: 100 }),
      trackedTask('cancelled', { status: 'cancelled', updatedAt: 100 }),
      trackedTask('other-project', { projectId: 'project-2', updatedAt: 100 }),
      trackedTask('other-type', { taskType: 'outline_expand', updatedAt: 100 }),
    );
    expect(selectActiveOutlineGenerateTask(tasks, 'project-1')).toBe(expected);
    expect(selectHasActiveOutlineGenerateTask(tasks, 'project-1')).toBe(true);
    expect(selectActiveOutlineGenerateTask(tasks)).toBeNull();
    expect(selectHasActiveOutlineGenerateTask(tasks, 'missing-project')).toBe(false);
  });

  test('treats single and batch expansion as the same active task family', () => {
    const expected = trackedTask('batch', { taskType: 'outline_batch_expand', updatedAt: 20 });
    const tasks = taskMap(
      trackedTask('single', { taskType: 'outline_expand' }),
      expected,
      trackedTask('generate', { updatedAt: 100 }),
      trackedTask('done', { taskType: 'outline_expand', status: 'completed', updatedAt: 100 }),
      trackedTask('foreign', { taskType: 'outline_expand', projectId: 'project-2', updatedAt: 100 }),
    );
    expect(selectActiveOutlineExpandTask(tasks, 'project-1')).toBe(expected);
    expect(selectHasActiveOutlineExpandTask(tasks, 'project-1')).toBe(true);
    expect(selectActiveOutlineExpandTask(tasks, null)).toBeNull();
    expect(selectHasActiveOutlineExpandTask({}, 'project-1')).toBe(false);
  });

  test('replays the latest completed expansion with a result using completion time', () => {
    // Node 环境没有 sessionStorage，选择器仍应按未处理结果执行默认回放。
    const tasks = taskMap(
      trackedTask('single', { taskType: 'outline_expand', status: 'completed', result: {}, updatedAt: 100, completedAt: 20 }),
      trackedTask('batch', { taskType: 'outline_batch_expand', status: 'completed', result: {}, updatedAt: 10, completedAt: 30 }),
      trackedTask('no-result', { taskType: 'outline_expand', status: 'completed', updatedAt: 200 }),
      trackedTask('running', { taskType: 'outline_expand', result: {}, updatedAt: 200 }),
      trackedTask('generate', { status: 'completed', result: {}, updatedAt: 200 }),
      trackedTask('foreign', { taskType: 'outline_expand', status: 'completed', result: {}, projectId: 'project-2', updatedAt: 200 }),
    );
    expect(selectOutlineReplayTaskSignature(tasks, 'project-1')).toBe('batch:latest:outline_batch_expand:30');
    expect(selectOutlineReplayTaskSignature(tasks)).toBe('');
    expect(selectOutlineReplayTaskSignature(tasks, 'missing-project')).toBe('');
    expect(selectOutlineReplayTaskSignature(taskMap(trackedTask('fallback', {
      taskType: 'outline_expand', status: 'completed', result: {}, updatedAt: 40,
    })), 'project-1')).toBe('fallback:latest:outline_expand:40');
  });

  test('refreshes completed generate tasks even when result payload is absent', () => {
    const tasks = taskMap(
      trackedTask('older', { status: 'completed', updatedAt: 100, completedAt: 20 }),
      trackedTask('newer', { status: 'completed', updatedAt: 10, completedAt: 30 }),
      trackedTask('running', { updatedAt: 200 }),
      trackedTask('expand', { taskType: 'outline_expand', status: 'completed', updatedAt: 200 }),
      trackedTask('foreign', { status: 'completed', projectId: 'project-2', updatedAt: 200 }),
    );
    expect(selectOutlineGenerateRefreshTaskSignature(tasks, 'project-1')).toBe('newer:30');
    expect(selectOutlineGenerateRefreshTaskSignature(tasks, null)).toBe('');
    expect(selectOutlineGenerateRefreshTaskSignature({}, 'project-1')).toBe('');
    expect(selectOutlineGenerateRefreshTaskSignature(taskMap(trackedTask('fallback', {
      status: 'completed', updatedAt: 40,
    })), 'project-1')).toBe('fallback:40');
  });
});
