import { message } from 'antd';
import {
  loadCachedProjectWritingStyles,
  type ProjectWritingStyleCacheEntry,
} from '../../../services/projectWritingStyleCache';
import type { WritingStyle } from '../../../types';

type LoadProjectWritingStyles = (projectId: string) => Promise<{ styles: WritingStyle[] }>;
type LoadCachedProjectWritingStyles = (
  projectId: string,
  loader: () => Promise<ProjectWritingStyleCacheEntry | undefined>,
) => Promise<ProjectWritingStyleCacheEntry | undefined>;

const loadProjectWritingStyles: LoadProjectWritingStyles = async (projectId) => {
  const { writingStyleApi } = await import('../../../services/modules/writingStyles');
  return writingStyleApi.getProjectStyles(projectId);
};

const reportWritingStylesLoadError = (error: unknown): void => {
  console.error('Failed to load writing styles.', error);
  message.error('Failed to load writing styles.');
};

function applyWritingStylesToOwner({
  entry,
  isOwnerActive,
  setWritingStyles,
  setSelectedStyleId,
  areWritingStylesEqual,
}: {
  entry: ProjectWritingStyleCacheEntry | undefined;
  isOwnerActive: () => boolean;
  setWritingStyles: (value: WritingStyle[] | ((previousStyles: WritingStyle[]) => WritingStyle[])) => void;
  setSelectedStyleId: (value: number | undefined | ((previousStyleId: number | undefined) => number | undefined)) => void;
  areWritingStylesEqual: (leftStyles: WritingStyle[], rightStyles: WritingStyle[]) => boolean;
}): void {
  if (!entry || !isOwnerActive()) {
    return;
  }

  setWritingStyles((previousStyles) => (
    areWritingStylesEqual(previousStyles, entry.styles) ? previousStyles : entry.styles
  ));
  setSelectedStyleId((previousStyleId) => (
    previousStyleId === entry.defaultStyleId ? previousStyleId : entry.defaultStyleId
  ));
}

export async function loadChapterWritingStyles({
  projectId,
  setWritingStyles,
  setSelectedStyleId,
  normalizeWritingStyleOptions,
  areWritingStylesEqual,
  isOwnerActive,
  loadProjectStyles = loadProjectWritingStyles,
  loadCachedStyles = loadCachedProjectWritingStyles,
  reportLoadError = reportWritingStylesLoadError,
}: {
  projectId: string;
  setWritingStyles: (value: WritingStyle[] | ((previousStyles: WritingStyle[]) => WritingStyle[])) => void;
  setSelectedStyleId: (value: number | undefined | ((previousStyleId: number | undefined) => number | undefined)) => void;
  normalizeWritingStyleOptions: (styles: WritingStyle[]) => WritingStyle[];
  areWritingStylesEqual: (leftStyles: WritingStyle[], rightStyles: WritingStyle[]) => boolean;
  isOwnerActive: () => boolean;
  loadProjectStyles?: LoadProjectWritingStyles;
  loadCachedStyles?: LoadCachedProjectWritingStyles;
  reportLoadError?: (error: unknown) => void;
}): Promise<void> {
  const entry = await loadCachedStyles(projectId, async () => {
    try {
      const response = await loadProjectStyles(projectId);
      const normalizedStyles = normalizeWritingStyleOptions(response.styles);
      const defaultStyle = normalizedStyles.find((style) => style.is_default);
      return {
        styles: normalizedStyles,
        defaultStyleId: defaultStyle?.id,
      };
    } catch (error) {
      reportLoadError(error);
      return undefined;
    }
  });

  applyWritingStylesToOwner({
    entry,
    isOwnerActive,
    setWritingStyles,
    setSelectedStyleId,
    areWritingStylesEqual,
  });
}
