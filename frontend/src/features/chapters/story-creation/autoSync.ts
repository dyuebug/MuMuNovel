import { useEffect, type MutableRefObject } from 'react';
import {
  areStoryBeatPlannerDraftsEqual,
  areStorySceneOutlineDraftsEqual,
  isStoryBeatPlannerDraftEmpty,
  isStorySceneOutlineDraftEmpty,
  type StoryBeatPlannerDraft,
  type StorySceneOutlineDraft,
} from '../../../utils/storyCreationDraft';

export function syncStoryCreationBriefDraft({
  defaultBrief,
  previousAutoBrief,
  setAutoBriefRef,
  setBriefDraft,
}: {
  defaultBrief: string;
  previousAutoBrief: string;
  setAutoBriefRef: (value: string) => void;
  setBriefDraft: (update: (prev: string) => string) => void;
}): void {
  setBriefDraft((prev) => {
    if (!prev.trim() || prev === previousAutoBrief) {
      return defaultBrief;
    }
    return prev;
  });

  setAutoBriefRef(defaultBrief);
}

export function syncStoryBeatPlannerDraft({
  systemPlanner,
  previousAutoPlanner,
  setAutoPlannerRef,
  setPlannerDraft,
}: {
  systemPlanner: StoryBeatPlannerDraft;
  previousAutoPlanner: StoryBeatPlannerDraft;
  setAutoPlannerRef: (value: StoryBeatPlannerDraft) => void;
  setPlannerDraft: (update: (prev: StoryBeatPlannerDraft) => StoryBeatPlannerDraft) => void;
}): void {
  setPlannerDraft((prev) => {
    if (isStoryBeatPlannerDraftEmpty(prev) || areStoryBeatPlannerDraftsEqual(prev, previousAutoPlanner)) {
      return systemPlanner;
    }
    return prev;
  });

  setAutoPlannerRef(systemPlanner);
}

export function syncStorySceneOutlineDraft({
  suggestedOutline,
  previousSuggestedOutline,
  setAutoSceneOutlineRef,
  setSceneOutlineDraft,
}: {
  suggestedOutline: StorySceneOutlineDraft;
  previousSuggestedOutline: StorySceneOutlineDraft;
  setAutoSceneOutlineRef: (value: StorySceneOutlineDraft) => void;
  setSceneOutlineDraft: (update: (prev: StorySceneOutlineDraft) => StorySceneOutlineDraft) => void;
}): void {
  setSceneOutlineDraft((prev) => {
    if (isStorySceneOutlineDraftEmpty(prev) || areStorySceneOutlineDraftsEqual(prev, previousSuggestedOutline)) {
      return suggestedOutline;
    }
    return prev;
  });

  setAutoSceneOutlineRef(suggestedOutline);
}

interface AutoDraftOptions {
  defaultBrief: string;
  autoBriefRef: MutableRefObject<string>;
  systemPlanner: StoryBeatPlannerDraft;
  autoPlannerRef: MutableRefObject<StoryBeatPlannerDraft>;
  suggestedOutline: StorySceneOutlineDraft;
  autoSceneOutlineRef: MutableRefObject<StorySceneOutlineDraft>;
  setBriefDraft: (update: (prev: string) => string) => void;
  setPlannerDraft: (update: (prev: StoryBeatPlannerDraft) => StoryBeatPlannerDraft) => void;
  setSceneOutlineDraft: (update: (prev: StorySceneOutlineDraft) => StorySceneOutlineDraft) => void;
}

export function useStoryCreationAutoDrafts({
  defaultBrief, autoBriefRef, setBriefDraft,
  systemPlanner, autoPlannerRef, setPlannerDraft,
  suggestedOutline, autoSceneOutlineRef, setSceneOutlineDraft,
}: AutoDraftOptions) {
  useEffect(() => {
    syncStoryCreationBriefDraft({
      defaultBrief,
      previousAutoBrief: autoBriefRef.current,
      setAutoBriefRef: (value) => { autoBriefRef.current = value; },
      setBriefDraft,
    });
    syncStoryBeatPlannerDraft({
      systemPlanner,
      previousAutoPlanner: autoPlannerRef.current,
      setAutoPlannerRef: (value) => { autoPlannerRef.current = value; },
      setPlannerDraft,
    });
    syncStorySceneOutlineDraft({
      suggestedOutline,
      previousSuggestedOutline: autoSceneOutlineRef.current,
      setAutoSceneOutlineRef: (value) => { autoSceneOutlineRef.current = value; },
      setSceneOutlineDraft,
    });
  }, [
    defaultBrief, autoBriefRef, setBriefDraft,
    systemPlanner, autoPlannerRef, setPlannerDraft,
    suggestedOutline, autoSceneOutlineRef, setSceneOutlineDraft,
  ]);
}
