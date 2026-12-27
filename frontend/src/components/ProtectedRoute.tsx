import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Button, Result, theme } from 'antd';
import { Navigate, useLocation } from 'react-router-dom';
import LoadingScreen from './LoadingScreen';
import { clearAuthStatusCache, resolveAuthStatus } from '../utils/authStatus';
import type { AuthResolution } from '../utils/authStatus';
import { buildLoginUrl, getLocationRedirect } from '../utils/loginRedirect';

interface ProtectedRouteProps {
  children: ReactNode;
}

export default function ProtectedRoute({ children }: ProtectedRouteProps) {
  const [authState, setAuthState] = useState<AuthResolution | null>(null);
  const location = useLocation();
  const { token } = theme.useToken();
  const mountedRef = useRef(true);
  const requestIdRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;

    const checkAuth = async () => {
      requestIdRef.current += 1;
      const requestId = requestIdRef.current;
      const resolvedState = await resolveAuthStatus();
      if (mountedRef.current && requestIdRef.current === requestId) {
        setAuthState(resolvedState);
      }
    };

    void checkAuth();

    return () => {
      mountedRef.current = false;
      requestIdRef.current += 1;
    };
  }, []);

  if (authState === null) {
    return <LoadingScreen message="正在检查工作区访问权限..." minHeight="100vh" />;
  }

  if (authState.serviceUnavailable) {
    return (
      <main style={{ minHeight: '100dvh', display: 'grid', placeItems: 'center', background: token.colorBgLayout }}>
        <Result
          status="warning"
          title="服务暂时不可用"
          subTitle="无法连接到认证服务。请确认服务和数据库已启动，再重新检测。"
          extra={(
            <Button
              type="primary"
              onClick={() => {
                clearAuthStatusCache();
                window.location.reload();
              }}
            >
              重新检测
            </Button>
          )}
        />
      </main>
    );
  }

  if (!authState.authenticated) {
    return <Navigate to={buildLoginUrl(getLocationRedirect(location))} replace />;
  }

  return <>{children}</>;
}
