import { alphaColor } from '../theme/alphaColor';
import { useState, useEffect, useRef, useCallback } from 'react';
import { Dropdown, Avatar, Space, Typography, message, Modal, Form, Input, Button, theme } from 'antd';
import { UserOutlined, LogoutOutlined, TeamOutlined, DownOutlined, LockOutlined } from '@ant-design/icons';
import { authApi } from '../services/modules/auth';
import { clearAuthStatusCache } from '../utils/authStatus';
import { sessionManager } from '../utils/sessionManager';
import type { User } from '../types';
import type { MenuProps } from 'antd';
import { useNavigate } from 'react-router-dom';
import { getApiErrorMessage } from '../utils/httpError';
import { useMobileLayout } from '../hooks/useMobileLayout';

const { Text } = Typography;

interface UserMenuProps {
  /** 是否总是显示完整信息（用于移动端侧边栏） */
  showFullInfo?: boolean;
  /** 紧凑模式（用于折叠侧边栏，仅展示头像） */
  compact?: boolean;
}

export default function UserMenu({ showFullInfo = false, compact = false }: UserMenuProps) {
  const navigate = useNavigate();
  const isMobile = useMobileLayout();
  const [currentUser, setCurrentUser] = useState<User | null>(null);
  const [showChangePassword, setShowChangePassword] = useState(false);
  const [changePasswordForm] = Form.useForm();
  const [changingPassword, setChangingPassword] = useState(false);
  const { token } = theme.useToken();
  const isCompactInfoHidden = compact || (isMobile && !showFullInfo);
  const mountedRef = useRef(true);
  const userRequestIdRef = useRef(0);
  const passwordRequestIdRef = useRef(0);
  const logoutRequestIdRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      userRequestIdRef.current += 1;
      passwordRequestIdRef.current += 1;
      logoutRequestIdRef.current += 1;
    };
  }, []);

  const beginRequest = useCallback((ref: React.MutableRefObject<number>) => {
    ref.current += 1;
    return ref.current;
  }, []);

  const isRequestActive = useCallback((ref: React.MutableRefObject<number>, requestId: number) => {
    return mountedRef.current && ref.current === requestId;
  }, []);

  const loadCurrentUser = useCallback(async () => {
    const requestId = beginRequest(userRequestIdRef);
    try {
      const user = await authApi.getCurrentUser();
      if (!isRequestActive(userRequestIdRef, requestId)) {
        return;
      }
      setCurrentUser(user);
    } catch (error) {
      if (!isRequestActive(userRequestIdRef, requestId)) {
        return;
      }
      console.error('获取用户信息失败:', error);
    }
  }, [beginRequest, isRequestActive]);

  useEffect(() => {
    void loadCurrentUser();
  }, [loadCurrentUser]);

  const handleLogout = async () => {
    const requestId = beginRequest(logoutRequestIdRef);
    sessionManager.stop();
    try {
      await authApi.logout();
      if (!isRequestActive(logoutRequestIdRef, requestId)) {
        return;
      }
      clearAuthStatusCache();
      message.success('已退出登录');
      window.location.href = '/login';
    } catch (error) {
      if (!isRequestActive(logoutRequestIdRef, requestId)) {
        return;
      }
      sessionManager.start();
      console.error('退出登录失败:', error);
      message.error('退出登录失败');
    }
  };

  const handleShowUserManagement = () => {
    if (!currentUser?.is_admin) {
      message.warning('只有管理员可以访问用户管理');
      return;
    }
    navigate('/user-management');
  };

  const closePasswordModal = () => {
    setShowChangePassword(false);
    changePasswordForm.resetFields();
  };

  const handleChangePassword = async (values: { newPassword: string }) => {
    const requestId = beginRequest(passwordRequestIdRef);
    try {
      setChangingPassword(true);
      await authApi.setPassword(values.newPassword);
      if (!isRequestActive(passwordRequestIdRef, requestId)) {
        return;
      }
      message.success('密码修改成功');
      closePasswordModal();
    } catch (error: unknown) {
      if (!isRequestActive(passwordRequestIdRef, requestId)) {
        return;
      }
      console.error('修改密码失败:', error);
      message.error(getApiErrorMessage(error, '修改密码失败'));
    } finally {
      if (isRequestActive(passwordRequestIdRef, requestId)) {
        setChangingPassword(false);
      }
    }
  };

  if (!currentUser) {
    return null;
  }

  const displayName = currentUser.display_name || currentUser.username;
  const role = currentUser.is_admin ? '管理员' : '个人账号';
  const menuItems: MenuProps['items'] = [
    {
      key: 'user-info',
      label: (
        <div style={{ padding: '4px 0', maxWidth: 'min(240px, 70vw)' }}>
          <Text strong style={{ display: 'block', whiteSpace: 'normal', overflowWrap: 'anywhere' }}>
            {displayName}
          </Text>
          <Text type="secondary" style={{ fontSize: 12 }}>
            {role}
            {Number.isFinite(currentUser.trust_level) && ` · 信任等级 ${currentUser.trust_level}`}
          </Text>
        </div>
      ),
      disabled: true,
    },
    {
      type: 'divider',
    },
    ...(currentUser?.is_admin ? [
      {
        key: 'user-management',
        icon: <TeamOutlined />,
        label: '用户管理',
        onClick: handleShowUserManagement,
      },
      {
        type: 'divider' as const,
      }
    ] : []),
    {
      key: 'change-password',
      icon: <LockOutlined />,
      label: '修改密码',
      onClick: () => setShowChangePassword(true),
    },
    {
      type: 'divider',
    },
    {
      key: 'logout',
      icon: <LogoutOutlined />,
      label: '退出登录',
      onClick: handleLogout,
    },
  ];

  return (
    <>
      <Dropdown
        menu={{ items: menuItems }}
        placement="bottomRight"
        trigger={['click']}
      >
        <Button
          aria-label={`账号菜单，${displayName}，${role}`}
          title={displayName}
          style={{
            width: isCompactInfoHidden ? 44 : '100%',
            maxWidth: '100%',
            minWidth: 0,
            height: isCompactInfoHidden ? 44 : 'auto',
            padding: isCompactInfoHidden ? 4 : '8px 10px',
            gap: 8,
            boxShadow: 'none',
            borderColor: alphaColor(token.colorPrimary, 0.16),
          }}
        >
          <Avatar
            src={currentUser.avatar_url}
            icon={<UserOutlined />}
            size={32}
            style={{ backgroundColor: token.colorPrimary, flexShrink: 0 }}
          />
          {!isCompactInfoHidden && (
            <>
              <span style={{ flex: 1, minWidth: 0, textAlign: 'left' }}>
                <Text strong ellipsis style={{ display: 'block', maxWidth: 180 }}>{displayName}</Text>
                <Text type="secondary" style={{ display: 'block', fontSize: 12, fontWeight: 400 }}>{role}</Text>
              </span>
              <DownOutlined style={{ fontSize: 11, color: token.colorTextSecondary }} />
            </>
          )}
        </Button>
      </Dropdown>

      <Modal
        title="修改登录密码"
        open={showChangePassword}
        onCancel={closePasswordModal}
        footer={null}
        width={420}
        centered
      >
        <Form
          form={changePasswordForm}
          layout="vertical"
          onFinish={handleChangePassword}
          autoComplete="off"
        >
          <Text type="secondary" style={{ display: 'block', marginBottom: 16, overflowWrap: 'anywhere' }}>
            当前账号 {displayName}
          </Text>
          <Form.Item
            label="新密码"
            name="newPassword"
            rules={[
              { required: true, message: '请输入新密码' },
              { min: 6, message: '密码至少6个字符' },
            ]}
          >
            <Input.Password
              prefix={<LockOutlined />}
              placeholder="请输入新密码（至少6个字符）"
              autoComplete="new-password"
            />
          </Form.Item>

          <Form.Item
            label="确认密码"
            name="confirmPassword"
            dependencies={['newPassword']}
            rules={[
              { required: true, message: '请确认新密码' },
              ({ getFieldValue }) => ({
                validator(_, value) {
                  if (!value || getFieldValue('newPassword') === value) {
                    return Promise.resolve();
                  }
                  return Promise.reject(new Error('两次输入的密码不一致'));
                },
              }),
            ]}
          >
            <Input.Password
              prefix={<LockOutlined />}
              placeholder="请再次输入新密码"
              autoComplete="new-password"
            />
          </Form.Item>

          <Form.Item style={{ marginBottom: 0 }}>
            <Space style={{ width: '100%', justifyContent: 'flex-end' }}>
              <Button onClick={closePasswordModal}>
                取消
              </Button>
              <Button type="primary" htmlType="submit" loading={changingPassword}>
                确认修改
              </Button>
            </Space>
          </Form.Item>
        </Form>
      </Modal>
    </>
  );
}
