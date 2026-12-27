import { Suspense, lazy, useCallback, useEffect, useRef, useState } from 'react';
import { Alert, Button, Divider, Form, Input, message, theme } from 'antd';
import { LockOutlined, UserOutlined } from '@ant-design/icons';
import { useNavigate, useSearchParams } from 'react-router-dom';
import { authApi } from '../../services/modules/auth';
import LoadingScreen from '../../components/LoadingScreen';
import WorkflowEntryFallback from '../../components/WorkflowEntryFallback';
import ThemeSwitch from '../../components/ThemeSwitch';
import { VERSION_INFO } from '../../config/version';
import { getHttpStatus } from '../../utils/httpError';
import { clearAuthStatusCache } from '../../utils/authStatus';
import { getRedirectFromSearchParams, saveLoginRedirect } from '../../utils/loginRedirect';
import './login.css';

const LazyAnnouncementModal = lazy(() => import('../../components/AnnouncementModal'));

export default function Login() {
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const [loading, setLoading] = useState(false);
  const [checking, setChecking] = useState(true);
  const [localAuthEnabled, setLocalAuthEnabled] = useState(false);
  const [linuxdoEnabled, setLinuxdoEnabled] = useState(false);
  const [form] = Form.useForm();
  const { token } = theme.useToken();
  const [showAnnouncement, setShowAnnouncement] = useState(false);
  const [serviceUnavailableMessage, setServiceUnavailableMessage] = useState('');
  const [loginErrorMessage, setLoginErrorMessage] = useState('');
  const mountedRef = useRef(true);
  const requestIdRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      requestIdRef.current += 1;
    };
  }, []);

  const beginRequest = useCallback(() => {
    requestIdRef.current += 1;
    return requestIdRef.current;
  }, []);

  const isRequestActive = useCallback((requestId: number) => {
    return mountedRef.current && requestIdRef.current === requestId;
  }, []);

  const resolveServiceUnavailableMessage = (error: unknown): string =>
    getHttpStatus(error) === 503
      ? '数据库服务暂时不可用，请先启动 PostgreSQL 或 Docker Desktop 后重试。'
      : '';

  const resolveLoginErrorMessage = (error: unknown): string => {
    if (error instanceof Error && error.message.trim()) {
      return error.message.trim();
    }

    return '登录失败，请检查账号和密码后重试。';
  };

  useEffect(() => {
    const checkAuth = async () => {
      const requestId = beginRequest();
      try {
        await authApi.getCurrentUser();
        if (!isRequestActive(requestId)) {
          return;
        }
        setServiceUnavailableMessage('');
        const redirect = getRedirectFromSearchParams(searchParams);
        navigate(redirect);
      } catch (error) {
        if (!isRequestActive(requestId)) {
          return;
        }
        const currentUserServiceMessage = resolveServiceUnavailableMessage(error);
        setServiceUnavailableMessage(currentUserServiceMessage);

        try {
          const config = await authApi.getAuthConfig();
          if (!isRequestActive(requestId)) {
            return;
          }
          setLocalAuthEnabled(config.local_auth_enabled);
          setLinuxdoEnabled(config.linuxdo_enabled);
        } catch (configError) {
          if (!isRequestActive(requestId)) {
            return;
          }
          console.error('获取认证配置失败:', configError);
          setLocalAuthEnabled(true);
          setLinuxdoEnabled(true);

          const configServiceMessage = resolveServiceUnavailableMessage(configError);
          if (configServiceMessage) {
            setServiceUnavailableMessage(configServiceMessage);
          }
        }

        if (isRequestActive(requestId)) {
          setChecking(false);
        }
      }
    };

    void checkAuth();
  }, [beginRequest, isRequestActive, navigate, searchParams]);

  const handleLocalLogin = async (values: { username: string; password: string }) => {
    const requestId = beginRequest();
    try {
      setServiceUnavailableMessage('');
      setLoginErrorMessage('');
      setLoading(true);
      const response = await authApi.localLogin(values.username, values.password);
      if (!isRequestActive(requestId)) {
        return;
      }

      if (response.success) {
        message.success('登录成功！');

        const hideForever = localStorage.getItem('announcement_hide_forever');
        const hideToday = localStorage.getItem('announcement_hide_today');
        const today = new Date().toDateString();

        if (hideForever === 'true' || hideToday === today) {
          const redirect = getRedirectFromSearchParams(searchParams);
          clearAuthStatusCache();
          navigate(redirect);
        } else {
          setShowAnnouncement(true);
        }
      }
    } catch (error) {
      if (!isRequestActive(requestId)) {
        return;
      }
      console.error('本地登录失败:', error);
      const serviceMessage = resolveServiceUnavailableMessage(error);
      setServiceUnavailableMessage(serviceMessage);
      setLoginErrorMessage(serviceMessage ? '' : resolveLoginErrorMessage(error));
    } finally {
      if (isRequestActive(requestId)) {
        setLoading(false);
      }
    }
  };

  const handleLinuxDOLogin = async () => {
    const requestId = beginRequest();
    try {
      setServiceUnavailableMessage('');
      setLoginErrorMessage('');
      setLoading(true);
      const response = await authApi.getLinuxDOAuthUrl();
      if (!isRequestActive(requestId)) {
        return;
      }

      const redirect = getRedirectFromSearchParams(searchParams, '');
      saveLoginRedirect(redirect);

      window.location.href = response.auth_url;
    } catch (error) {
      if (!isRequestActive(requestId)) {
        return;
      }
      console.error('获取授权地址失败:', error);
      setServiceUnavailableMessage(resolveServiceUnavailableMessage(error));
      message.error('获取授权地址失败，请稍后重试');
    } finally {
      if (isRequestActive(requestId)) {
        setLoading(false);
      }
    }
  };

  const handleAnnouncementClose = () => {
    setShowAnnouncement(false);
    const redirect = getRedirectFromSearchParams(searchParams);
    clearAuthStatusCache();
    navigate(redirect);
  };

  const handleDoNotShowToday = () => {
    const today = new Date().toDateString();
    localStorage.setItem('announcement_hide_today', today);
  };

  const handleNeverShow = () => {
    localStorage.setItem('announcement_hide_forever', 'true');
  };

  if (checking) {
    return <LoadingScreen message="正在加载登录方式…" minHeight="100dvh" />;
  }

  return (
    <main className="login-page" style={{ background: token.colorBgContainer, color: token.colorText }}>
      {showAnnouncement && (
        <Suspense fallback={<WorkflowEntryFallback title="正在加载公告" />}>
          <LazyAnnouncementModal
            visible={showAnnouncement}
            onClose={handleAnnouncementClose}
            onDoNotShowToday={handleDoNotShowToday}
            onNeverShow={handleNeverShow}
          />
        </Suspense>
      )}
      <header className="login-header">
        <div className="login-brand">
          <img src="/logo.svg" alt="" width="30" height="30" />
          {VERSION_INFO.projectName}
        </div>
        <ThemeSwitch />
      </header>
      <section className="login-cover" aria-label="小说创作工作台">
        <div className="login-intro">
          <h1>落笔成章，<br />让故事生长。</h1>
          <p>在同一处整理灵感、构建人物，写下长篇的每一章。</p>
        </div>
        <img className="login-landscape" src="/ink-landscape.svg" alt="" />
      </section>
      <section className="login-panel">
        <div className="login-fields">
          <h2>欢迎回来</h2>
          <p style={{ color: token.colorTextSecondary }}>登录 {VERSION_INFO.projectName}，继续你的创作。</p>
          {serviceUnavailableMessage && (
            <Alert
              data-testid="login-service-unavailable-alert"
              type="warning"
              showIcon
              message="服务暂时不可用"
              description={serviceUnavailableMessage}
            />
          )}
          {loginErrorMessage && (
            <Alert
              data-testid="login-error-alert"
              type="error"
              showIcon
              message="登录失败"
              description={loginErrorMessage}
            />
          )}
          {localAuthEnabled && (
            <Form
              form={form}
              layout="vertical"
              onFinish={handleLocalLogin}
              onValuesChange={() => setLoginErrorMessage('')}
              size="large"
              requiredMark={false}
            >
              <Form.Item name="username" label="管理账号" rules={[{ required: true, message: '请输入管理账号' }]}>
                <Input
                  prefix={<UserOutlined style={{ color: token.colorTextTertiary }} />}
                  placeholder="请输入管理账号"
                  autoComplete="username"
                />
              </Form.Item>
              <Form.Item name="password" label="访问密钥" rules={[{ required: true, message: '请输入访问密钥' }]}>
                <Input.Password
                  prefix={<LockOutlined style={{ color: token.colorTextTertiary }} />}
                  placeholder="请输入访问密钥"
                  autoComplete="current-password"
                />
              </Form.Item>
              <Button htmlType="submit" type="primary" block loading={loading}>登录创作工作台</Button>
            </Form>
          )}
          {linuxdoEnabled && (
            <>
              {localAuthEnabled && <Divider plain>或</Divider>}
              <Button size="large" loading={loading} onClick={handleLinuxDOLogin} block>
                使用 LinuxDO OAuth 登录
              </Button>
              <p className="login-hint" style={{ color: token.colorTextSecondary }}>首次使用 LinuxDO 登录会自动创建账号。</p>
            </>
          )}
          {!localAuthEnabled && !linuxdoEnabled && (
            <Alert
              type="warning"
              showIcon
              message="当前未启用可用登录方式"
              description="请联系管理员在系统配置中启用本地登录或 LinuxDO OAuth 登录。"
            />
          )}
        </div>
      </section>
    </main>
  );
}
