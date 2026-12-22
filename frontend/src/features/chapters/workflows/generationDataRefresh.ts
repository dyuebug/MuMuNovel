export interface SingleChapterGenerationDataRefreshDependencies {
  refreshChapters: (projectId?: string) => Promise<unknown>;
  refreshProject: (projectId: string) => Promise<unknown>;
}

export interface ChapterProjectPageDataRefreshDependencies<TChapter> {
  refreshChapters: (projectId: string) => Promise<TChapter[]>;
  refreshProject: (projectId: string) => Promise<unknown>;
  refreshAnalysis: (chapters: TChapter[]) => Promise<unknown>;
}

// 新项目立即刷新，旧请求结束时只能清理自己的记录。
export function createChapterPageRefresh() {
  let pending: { projectId: string; promise: Promise<void> } | undefined;

  return (projectId: string, refresh: () => Promise<void>): Promise<void> => {
    if (pending?.projectId === projectId) return pending.promise;
    const promise = refresh().finally(() => {
      if (pending?.promise === promise) pending = undefined;
    });
    pending = { projectId, promise };
    return promise;
  };
}

export async function refreshChapterProjectPageData<TChapter>(
  projectId: string,
  dependencies: ChapterProjectPageDataRefreshDependencies<TChapter>,
): Promise<void> {
  const [chaptersResult, projectResult] = await Promise.allSettled([
    dependencies.refreshChapters(projectId),
    dependencies.refreshProject(projectId),
  ]);
  const refreshResults: PromiseSettledResult<unknown>[] = [chaptersResult, projectResult];

  if (chaptersResult.status === 'fulfilled') {
    const [analysisResult] = await Promise.allSettled([
      dependencies.refreshAnalysis(chaptersResult.value),
    ]);
    refreshResults.push(analysisResult);
  }

  const failures = refreshResults.filter(
    (result): result is PromiseRejectedResult => result.status === 'rejected',
  );
  if (failures.length) {
    throw new AggregateError(
      failures.map((failure) => failure.reason),
      'Failed to refresh chapter project page data',
    );
  }
}

export async function refreshSingleChapterGenerationData(
  projectId: string | undefined,
  dependencies: SingleChapterGenerationDataRefreshDependencies,
): Promise<void> {
  const refreshes = [dependencies.refreshChapters(projectId)];
  if (projectId) {
    refreshes.push(dependencies.refreshProject(projectId));
  }
  await Promise.all(refreshes);
}
