/* eslint-disable react-refresh/only-export-components */
import { useCallback, useState } from 'react';
import { flushSync } from 'react-dom';
import { createRoot, type Root } from 'react-dom/client';

import { useChapterQualityMetricsSession } from '../../src/features/chapters/hooks/useChapterQualityMetricsSession';
import type {
  ChapterQualityMetrics,
  ChapterQualityMetricsResponse,
} from '../../src/types';

interface DeferredRequest {
  promise: Promise<ChapterQualityMetricsResponse>;
  reject: (error: unknown) => void;
  resolve: (response: ChapterQualityMetricsResponse) => void;
}

interface HarnessSnapshot {
  callbackScores: Array<number | null>;
  errors: string[];
  generatedAt: string | null;
  loading: boolean;
  metricsScore: number | null;
  profileVersion: string | null;
  requestKeys: string[];
}

const callbackScores: Array<number | null> = [];
const errors: string[] = [];
const requestCounts = new Map<string, number>();
const requestKeys: string[] = [];
const requests = new Map<string, DeferredRequest>();
let latestSnapshot: HarnessSnapshot;
let root: Root | null = null;
let updateHarness: ((chapterId: string | null, refreshToken: number) => void) | null = null;

const createDeferredRequest = (): DeferredRequest => {
  let resolve: DeferredRequest['resolve'] = () => undefined;
  let reject: DeferredRequest['reject'] = () => undefined;
  const promise = new Promise<ChapterQualityMetricsResponse>((resolvePromise, rejectPromise) => {
    resolve = resolvePromise;
    reject = rejectPromise;
  });
  return { promise, reject, resolve };
};

const loadMetrics = (chapterId: string) => {
  const attempt = (requestCounts.get(chapterId) ?? 0) + 1;
  requestCounts.set(chapterId, attempt);
  const requestKey = `${chapterId}:${attempt}`;
  const request = createDeferredRequest();
  requestKeys.push(requestKey);
  requests.set(requestKey, request);
  return request.promise;
};

const buildMetrics = (overallScore: number): ChapterQualityMetrics => ({
  overall_score: overallScore,
  conflict_chain_hit_rate: overallScore,
  rule_grounding_hit_rate: overallScore,
  outline_alignment_rate: overallScore,
  dialogue_naturalness_rate: overallScore,
  opening_hook_rate: overallScore,
  payoff_chain_rate: overallScore,
  cliffhanger_rate: overallScore,
});

function Harness() {
  const [configuration, setConfiguration] = useState({
    chapterId: 'chapter-a' as string | null,
    refreshToken: 0,
  });
  updateHarness = (chapterId, refreshToken) => {
    setConfiguration({ chapterId, refreshToken });
  };

  const onMetricsChange = useCallback((metrics: ChapterQualityMetrics | null) => {
    callbackScores.push(metrics?.overall_score ?? null);
  }, []);
  const reportError = useCallback((error: unknown) => {
    errors.push(error instanceof Error ? error.message : String(error));
  }, []);
  const session = useChapterQualityMetricsSession({
    chapterId: configuration.chapterId,
    loadMetrics,
    onMetricsChange,
    refreshToken: configuration.refreshToken,
    reportError,
  });
  latestSnapshot = {
    callbackScores: [...callbackScores],
    errors: [...errors],
    generatedAt: session.generatedAt,
    loading: session.loading,
    metricsScore: session.metrics?.overall_score ?? null,
    profileVersion: session.profileSummary?.version ?? null,
    requestKeys: [...requestKeys],
  };
  return null;
}

export function mountChapterQualityMetricsSessionHarness() {
  callbackScores.splice(0);
  errors.splice(0);
  requestCounts.clear();
  requestKeys.splice(0);
  requests.clear();
  latestSnapshot = {
    callbackScores: [],
    errors: [],
    generatedAt: null,
    loading: false,
    metricsScore: null,
    profileVersion: null,
    requestKeys: [],
  };
  const container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
  root.render(<Harness />);
}

export function updateChapterQualityMetricsSessionHarness(
  chapterId: string | null,
  refreshToken: number,
) {
  flushSync(() => {
    updateHarness?.(chapterId, refreshToken);
  });
}

export function resolveChapterQualityMetricsRequest(
  requestKey: string,
  overallScore: number,
) {
  requests.get(requestKey)?.resolve({
    chapter_id: requestKey.split(':')[0],
    has_metrics: true,
    latest_metrics: buildMetrics(overallScore),
    history_id: `history-${requestKey}`,
    generated_at: `2026-08-12T00:00:0${overallScore % 10}.000Z`,
    quality_profile_summary: { version: `profile-${overallScore}` },
  });
}

export function rejectChapterQualityMetricsRequest(requestKey: string, message: string) {
  requests.get(requestKey)?.reject(new Error(message));
}

export function readChapterQualityMetricsSessionHarness(): HarnessSnapshot {
  return latestSnapshot;
}

export function unmountChapterQualityMetricsSessionHarness() {
  root?.unmount();
  root = null;
  updateHarness = null;
}
