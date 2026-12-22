import { areAnalysisTaskSnapshotsEqual } from '../../store/chapterAnalysisUi';
import type { AnalysisTask } from '../../types';
import { hasChapterContent } from './chapterContent';

export type ChapterAnalysisTaskMap = Record<string, AnalysisTask>;

interface ChapterAnalysisSnapshotItem {
  id: string;
  content?: string | null;
  has_content?: boolean;
}

const hasPersistedAnalysisTask = (task?: AnalysisTask): task is AnalysisTask => (
  Boolean(task?.has_task) && task?.status !== 'none'
);

export const pruneAnalysisTasksForChapterSnapshot = (
  tasks: ChapterAnalysisTaskMap,
  chapters: readonly ChapterAnalysisSnapshotItem[],
): ChapterAnalysisTaskMap => {
  const eligibleChapterIds = new Set(
    chapters
      .filter(hasChapterContent)
      .map((chapter) => chapter.id),
  );
  const taskEntries = Object.entries(tasks);
  const hasStaleTask = taskEntries.some(([chapterId, task]) => (
    !eligibleChapterIds.has(chapterId) || !hasPersistedAnalysisTask(task)
  ));

  if (!hasStaleTask) {
    return tasks;
  }

  return Object.fromEntries(
    taskEntries.filter(([chapterId, task]) => (
      eligibleChapterIds.has(chapterId) && hasPersistedAnalysisTask(task)
    )),
  );
};

export const mergeAnalysisTaskStatusSnapshot = (
  tasks: ChapterAnalysisTaskMap,
  queriedChapterIds: readonly string[],
  responseItems: Readonly<ChapterAnalysisTaskMap>,
): ChapterAnalysisTaskMap => {
  let nextTasks = tasks;

  new Set(queriedChapterIds).forEach((chapterId) => {
    const previousTask = tasks[chapterId];
    const responseTask = responseItems[chapterId];

    if (!hasPersistedAnalysisTask(responseTask)) {
      if (!previousTask) {
        return;
      }

      if (nextTasks === tasks) {
        nextTasks = { ...tasks };
      }
      delete nextTasks[chapterId];
      return;
    }

    if (areAnalysisTaskSnapshotsEqual(previousTask, responseTask)) {
      return;
    }

    if (nextTasks === tasks) {
      nextTasks = { ...tasks };
    }
    nextTasks[chapterId] = responseTask;
  });

  return nextTasks;
};
