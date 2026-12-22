import { expect, test } from '@playwright/test';
import {
  syncStoryBeatPlannerDraft,
  syncStoryCreationBriefDraft,
  syncStorySceneOutlineDraft,
} from '../src/features/chapters/story-creation/autoSync';
import {
  EMPTY_STORY_BEAT_PLANNER_DRAFT as emptyPlanner,
  EMPTY_STORY_SCENE_OUTLINE_DRAFT as emptyOutline,
} from '../src/utils/storyCreationDraft';

for (const customized of [true, false]) {
  test('when suggestions vanish, ' + (customized ? 'keep manual edits' : 'clear untouched drafts'), () => {
    const previous = 'Automatic';
    const current = customized ? 'My own draft' : previous;
    const expected = customized ? current : '';
    let brief = current;
    let planner = { ...emptyPlanner, openingHook: current };
    let outline = { ...emptyOutline, setupScene: current };

    syncStoryCreationBriefDraft({
      defaultBrief: '',
      previousAutoBrief: previous,
      setAutoBriefRef: (value) => expect(value).toBe(''),
      setBriefDraft: (update) => { brief = update(brief); },
    });
    syncStoryBeatPlannerDraft({
      systemPlanner: emptyPlanner,
      previousAutoPlanner: { ...emptyPlanner, openingHook: previous },
      setAutoPlannerRef: (value) => expect(value).toEqual(emptyPlanner),
      setPlannerDraft: (update) => { planner = update(planner); },
    });
    syncStorySceneOutlineDraft({
      suggestedOutline: emptyOutline,
      previousSuggestedOutline: { ...emptyOutline, setupScene: previous },
      setAutoSceneOutlineRef: (value) => expect(value).toEqual(emptyOutline),
      setSceneOutlineDraft: (update) => { outline = update(outline); },
    });

    expect(brief).toBe(expected);
    expect(planner.openingHook).toBe(expected);
    expect(outline.setupScene).toBe(expected);
  });
}
