// 交由浏览器混色，支持主题令牌中的 CSS 变量。
export const alphaColor = (color: string, alpha: number) =>
  `color-mix(in srgb, ${color} ${(alpha * 100).toFixed(0)}%, transparent)`;
