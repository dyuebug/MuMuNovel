import { Segmented, Tooltip, theme } from 'antd';
import { alphaColor } from '../theme/alphaColor';
import type { ThemeMode } from '../theme/themeStorage';
import { useThemeMode } from '../theme/useThemeMode';

interface ThemeSwitchProps {
  size?: 'small' | 'middle' | 'large';
  block?: boolean;
}

const options = [
  { value: 'light', label: <Tooltip title="浅色模式">浅色</Tooltip> },
  { value: 'dark', label: <Tooltip title="深色模式">深色</Tooltip> },
  { value: 'system', label: <Tooltip title="跟随系统">系统</Tooltip> },
];

export default function ThemeSwitch({ size = 'middle', block = false }: ThemeSwitchProps) {
  const { mode, setMode } = useThemeMode();
  const { token } = theme.useToken();

  return (
    <Segmented
      aria-label="主题模式"
      size={size}
      value={mode}
      onChange={(value) => setMode(value as ThemeMode)}
      options={options}
      block={block}
      style={{ border: `1px solid ${alphaColor(token.colorPrimary, 0.16)}` }}
    />
  );
}
