export interface ChapterAnalysisTaskRequestTicket {
  projectId: string;
  ownerGeneration: number;
  chapterVersions: ReadonlyMap<string, number>;
}

export interface ChapterAnalysisTaskRequestFence {
  begin: (
    projectId: string,
    chapterIds: readonly string[],
  ) => ChapterAnalysisTaskRequestTicket;
  filterCurrentChapterIds: (
    ticket: ChapterAnalysisTaskRequestTicket,
    chapterIds?: readonly string[],
  ) => string[];
  filterCurrentItems: <T>(
    ticket: ChapterAnalysisTaskRequestTicket,
    items: Readonly<Record<string, T>>,
  ) => Record<string, T>;
  reset: (projectId?: string | null) => void;
}

export const createChapterAnalysisTaskRequestFence = (): ChapterAnalysisTaskRequestFence => {
  let activeProjectId: string | null = null;
  let ownerGeneration = 0;
  const chapterVersions = new Map<string, number>();

  const isCurrent = (
    ticket: ChapterAnalysisTaskRequestTicket,
    chapterId: string,
  ): boolean => (
    ticket.ownerGeneration === ownerGeneration
    && ticket.projectId === activeProjectId
    && ticket.chapterVersions.get(chapterId) === chapterVersions.get(chapterId)
  );

  return {
    begin: (projectId, requestedChapterIds) => {
      const ticketVersions = new Map<string, number>();

      new Set(requestedChapterIds).forEach((chapterId) => {
        const nextVersion = (chapterVersions.get(chapterId) ?? 0) + 1;
        chapterVersions.set(chapterId, nextVersion);
        ticketVersions.set(chapterId, nextVersion);
      });

      return {
        projectId,
        ownerGeneration,
        chapterVersions: ticketVersions,
      };
    },
    filterCurrentChapterIds: (ticket, requestedChapterIds) => (
      Array.from(requestedChapterIds ?? ticket.chapterVersions.keys())
        .filter((chapterId) => isCurrent(ticket, chapterId))
    ),
    filterCurrentItems: (ticket, items) => {
      const currentItems: Record<string, typeof items[string]> = {};

      Object.entries(items).forEach(([chapterId, item]) => {
        if (isCurrent(ticket, chapterId)) {
          currentItems[chapterId] = item;
        }
      });

      return currentItems;
    },
    reset: (projectId = null) => {
      activeProjectId = projectId;
      ownerGeneration += 1;
      chapterVersions.clear();
    },
  };
};
