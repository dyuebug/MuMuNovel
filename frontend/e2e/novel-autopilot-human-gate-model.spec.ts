import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

import { buildNovelAutopilotHumanGateViewModel } from '../src/features/novel-autopilot/humanGateModel';
import type { NovelAutopilotStepRun } from '../src/features/novel-autopilot/types';

const buildStep = (
  id: string,
  candidateId: string | null,
): NovelAutopilotStepRun => ({
  id,
  run_id: 'run-1',
  step_key: `chapter:0001:${id}`,
  step_type: 'chapter_generate',
  phase: 'chapter_loop',
  chapter_id: 'chapter-1',
  chapter_number: 1,
  attempt: 1,
  run_epoch: 1,
  status: 'failed',
  background_task_id: null,
  quality_decision: 'manual_review',
  error_code: 'chapter_generation_attempts_exhausted',
  candidate_id: candidateId,
  started_at: '2026-08-07T03:00:00Z',
  completed_at: '2026-08-07T03:01:00Z',
  created_at: '2026-08-07T03:00:00Z',
  updated_at: '2026-08-07T03:01:00Z',
});

test.describe('novel autopilot human gate model', () => {
  test('keeps human-gate modeling and rendering behind explicit ownership boundaries', async () => {
    const [modelSource, componentSource, workbenchSource] = await Promise.all([
      readFile(new URL('../src/features/novel-autopilot/humanGateModel.ts', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/NovelAutopilotHumanGate.tsx', import.meta.url), 'utf8'),
      readFile(new URL('../src/features/novel-autopilot/NovelAutopilotWorkbench.tsx', import.meta.url), 'utf8'),
    ]);

    expect(modelSource).not.toMatch(/from ['"](?:react|antd|@ant-design\/icons)['"]/);
    expect(modelSource).not.toMatch(/(?:window|document|localStorage|console)\./);
    expect(componentSource).toContain("from './humanGateModel'");
    expect(componentSource).not.toContain("from './NovelAutopilotWorkbench'");
    expect(workbenchSource).toContain("from './NovelAutopilotHumanGate'");
    expect(workbenchSource).not.toMatch(
      /const HumanGatePanel\b|candidateId\s*=\s*steps\.find|WAITING_HUMAN_PROVIDER_FAILURE_PREFIXES/,
    );
  });

  test('returns no panel outside paused and waiting-human states', () => {
    expect(buildNovelAutopilotHumanGateViewModel({
      runStatus: 'running',
      lastErrorCode: null,
      steps: [],
    })).toBeNull();
  });

  test('projects paused guidance without candidate actions', () => {
    expect(buildNovelAutopilotHumanGateViewModel({
      runStatus: 'paused',
      lastErrorCode: 'chapter_generation_attempts_exhausted',
      steps: [buildStep('step-old', 'step-old')],
    })).toEqual({
      mode: 'paused',
      title: '暂停期间指导',
      message: '流程已暂停，可以补充后续创作指导',
      candidateId: null,
      actions: ['save_guidance'],
    });
  });

  test('allows accept only when the latest step carries the waiting candidate', () => {
    const oldCandidate = buildStep('step-old-candidate', 'step-old-candidate');
    const latestWithoutCandidate = buildStep('step-latest', null);

    const staleProjection = buildNovelAutopilotHumanGateViewModel({
      runStatus: 'waiting_human',
      lastErrorCode: 'chapter_generation_attempts_exhausted',
      steps: [oldCandidate, latestWithoutCandidate],
    });
    const currentProjection = buildNovelAutopilotHumanGateViewModel({
      runStatus: 'waiting_human',
      lastErrorCode: 'chapter_generation_attempts_exhausted',
      steps: [latestWithoutCandidate, oldCandidate],
    });

    expect(staleProjection).toMatchObject({
      candidateId: null,
      actions: ['retry', 'repair', 'stop'],
    });
    expect(currentProjection).toMatchObject({
      candidateId: oldCandidate.id,
      message: '候选已保存，等待人工复核',
      actions: ['accept', 'retry', 'repair', 'stop'],
    });
  });

  test('explains provider, invalid result, invalid context, and generic waits', () => {
    const resolveMessage = (lastErrorCode: string | null) => (
      buildNovelAutopilotHumanGateViewModel({
        runStatus: 'waiting_human',
        lastErrorCode,
        steps: [],
      })?.message
    );

    expect(resolveMessage('chapter_repair_provider_timeout'))
      .toBe('模型 Provider 调用失败，未生成可供人工接受的候选');
    expect(resolveMessage('chapter_analysis_result_invalid'))
      .toBe('模型返回的章节结果无效，未生成可供人工接受的候选');
    expect(resolveMessage('chapter_repair_context_invalid'))
      .toBe('章节上下文无效，未生成可供人工接受的候选');
    expect(resolveMessage('novel_autopilot_execution_failed'))
      .toBe('自动流程正在等待人工决定');
  });
});
