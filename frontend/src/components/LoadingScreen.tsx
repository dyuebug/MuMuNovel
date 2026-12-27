import { Spin, theme } from 'antd';

interface LoadingScreenProps {
  message?: string;
  minHeight?: string | number;
}

export default function LoadingScreen({
  message = '加载中…',
  minHeight = '40vh',
}: LoadingScreenProps) {
  const { token } = theme.useToken();

  return (
    <div
      role="status"
      aria-live="polite"
      style={{
        minHeight,
        display: 'grid',
        placeContent: 'center',
        justifyItems: 'center',
        gap: 12,
        padding: 20,
        color: token.colorTextSecondary,
        background: token.colorBgLayout,
        textAlign: 'center',
      }}
    >
      <Spin />
      {message}
    </div>
  );
}
