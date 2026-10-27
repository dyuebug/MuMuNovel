import type { WritingStyle } from '../../types';

export const normalizeWritingStyleOptions = (styles: WritingStyle[]): WritingStyle[] => {
  const seenStyleIds = new Set<number>();
  const normalizedStyles: WritingStyle[] = [];

  styles.forEach((style) => {
    if (!Number.isFinite(style.id) || seenStyleIds.has(style.id)) {
      return;
    }

    seenStyleIds.add(style.id);
    normalizedStyles.push(style);
  });

  return normalizedStyles;
};

export const areWritingStylesEqual = (leftStyles: WritingStyle[], rightStyles: WritingStyle[]): boolean => (
  leftStyles.length === rightStyles.length
  && leftStyles.every((style, index) => {
    const rightStyle = rightStyles[index];
    return Boolean(rightStyle)
      && style.id === rightStyle.id
      && style.name === rightStyle.name
      && style.is_default === rightStyle.is_default
      && style.updated_at === rightStyle.updated_at;
  })
);
