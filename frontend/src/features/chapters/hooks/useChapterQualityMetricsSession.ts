import { useEffect, useRef, useState } from 'react';

import { chapterApi } from '../../../services/modules/chapters';
import type {
  ChapterQualityMetrics,
  ChapterQualityMetricsResponse,
  ChapterQualityProfileSummary,
} from '../../../types';

export interface ChapterQualityMetricsSessionState {
  generatedAt: string | null;
  loading: boolean;
  metrics: ChapterQualityMetrics | null;
  profileSummary: ChapterQualityProfileSummary | null;
}

export interface UseChapterQualityMetricsSessionOptions {
  chapterId: string | null;
  loadMetrics?: (chapterId: string) => Promise<ChapterQualityMetricsResponse>;
  onMetricsChange: (metrics: ChapterQualityMetrics | null) => void;
  refreshToken: number;
  reportError?: (error: unknown) => void;
}

interface ChapterQualityMetricsSessionRecord extends ChapterQualityMetricsSessionState {
  chapterId: string | null;
}

const EMPTY_SESSION_STATE: ChapterQualityMetricsSessionState = {
  generatedAt: null,
  loading: false,
  metrics: null,
  profileSummary: null,
};

const loadChapterQualityMetrics = (chapterId: string) => (
  chapterApi.getChapterQualityMetrics(chapterId)
);

const reportChapterQualityMetricsError = (error: unknown) => {
  console.error('Failed to load chapter quality metrics.', error);
};

const buildResolvedSession = (
  chapterId: string,
  response: ChapterQualityMetricsResponse,
): ChapterQualityMetricsSessionRecord => {
  const metrics = response.has_metrics && response.latest_metrics
    ? response.latest_metrics
    : null;

  return {
    chapterId,
    generatedAt: metrics ? response.generated_at : null,
    loading: false,
    metrics,
    profileSummary: response.quality_profile_summary ?? null,
  };
};

export function useChapterQualityMetricsSession({
  chapterId,
  loadMetrics = loadChapterQualityMetrics,
  onMetricsChange,
  refreshToken,
  reportError = reportChapterQualityMetricsError,
}: UseChapterQualityMetricsSessionOptions): ChapterQualityMetricsSessionState {
  const [session, setSession] = useState<ChapterQualityMetricsSessionRecord>({
    chapterId: null,
    ...EMPTY_SESSION_STATE,
  });
  const activeChapterIdRef = useRef<string | null>(null);
  const requestGenerationRef = useRef(0);
  const onMetricsChangeRef = useRef(onMetricsChange);
  const reportErrorRef = useRef(reportError);
  onMetricsChangeRef.current = onMetricsChange;
  reportErrorRef.current = reportError;

  useEffect(() => {
    requestGenerationRef.current += 1;
    const requestGeneration = requestGenerationRef.current;
    const chapterChanged = activeChapterIdRef.current !== chapterId;
    activeChapterIdRef.current = chapterId;

    if (!chapterId) {
      setSession({ chapterId: null, ...EMPTY_SESSION_STATE });
      onMetricsChangeRef.current(null);
      return () => {
        requestGenerationRef.current += 1;
      };
    }

    setSession((current) => (
      current.chapterId === chapterId
        ? { ...current, loading: true }
        : { chapterId, ...EMPTY_SESSION_STATE, loading: true }
    ));
    if (chapterChanged) {
      onMetricsChangeRef.current(null);
    }

    const isCurrentRequest = () => requestGenerationRef.current === requestGeneration;
    void loadMetrics(chapterId)
      .then((response) => {
        if (!isCurrentRequest()) {
          return;
        }
        const nextSession = buildResolvedSession(chapterId, response);
        setSession(nextSession);
        onMetricsChangeRef.current(nextSession.metrics);
      })
      .catch((error: unknown) => {
        if (!isCurrentRequest()) {
          return;
        }
        reportErrorRef.current(error);
        setSession({ chapterId, ...EMPTY_SESSION_STATE });
        onMetricsChangeRef.current(null);
      });

    return () => {
      requestGenerationRef.current += 1;
    };
  }, [chapterId, loadMetrics, refreshToken]);

  if (session.chapterId !== chapterId) {
    return chapterId
      ? { ...EMPTY_SESSION_STATE, loading: true }
      : EMPTY_SESSION_STATE;
  }

  return session;
}
