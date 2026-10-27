import { authApi } from '../services/modules/auth';
import { clearAuthStatusCache } from './authStatus';
import { buildLoginUrlFromLocation } from './loginRedirect';
import { message } from 'antd';
import { createSessionManagerRuntime } from './sessionManagerRuntime';

const activityEvents = ['mousedown', 'keydown', 'scroll', 'touchstart'] as const;

/**
 * 会话管理工具
 * 负责监控会话状态、自动刷新和过期处理
 */
class SessionManager {
  private readonly runtime = createSessionManagerRuntime({
    timer: {
      setTimeout: (callback, delayMs) => window.setTimeout(callback, delayMs),
      clearTimeout: (handle) => window.clearTimeout(handle),
    },
    now: Date.now,
    getSessionExpireTime: () => this.getSessionExpireTime(),
    refreshSession: () => authApi.refreshSession(),
    onMonitoringStarted: (remainingMinutes) => {
      console.log(`[SessionManager] 启动监控，剩余 ${remainingMinutes} 分钟`);
      activityEvents.forEach((event) => {
        document.addEventListener(event, this.handleUserActivity, { passive: true });
      });
    },
    onMonitoringStopped: () => {
      console.log('[SessionManager] 停止会话监控');
      activityEvents.forEach((event) => {
        document.removeEventListener(event, this.handleUserActivity);
      });
    },
    onWarning: (remainingMinutes) => {
      message.warning({
        content: `您的登录状态将在 ${remainingMinutes} 分钟后过期，请注意保存数据`,
        duration: 10,
      });
    },
    onRefreshSucceeded: (result) => {
      console.log(`[SessionManager] 自动续期成功，延长 ${result.remaining_minutes} 分钟`);
      message.success({
        content: '登录状态已自动延长',
        duration: 2,
      });
    },
    onExpired: () => this.handleSessionExpired(),
  });

  /**
   * 启动会话监控
   */
  start() {
    this.runtime.start();
  }

  /**
   * 停止会话监控
   */
  stop() {
    this.runtime.stop();
  }

  /**
   * 处理会话过期
   */
  private async handleSessionExpired() {
    const currentPath = window.location.pathname;
    const redirectTarget = buildLoginUrlFromLocation(window.location);
    // 如果已经在登录页或回调页，不显示错误提示
    if (currentPath === '/login' || currentPath === '/auth/callback') {
      return;
    }

    // 调用登出接口清除服务器端的 Cookie
    try {
      await authApi.logout();
    } catch {
      // 即使登出失败也继续跳转
    }

    clearAuthStatusCache();

    message.error({
      content: '登录已过期，请重新登录',
      duration: 3,
    });

    // 延迟跳转，让用户看到提示
    setTimeout(() => {
      window.location.href = redirectTarget;
    }, 1000);
  }

  /**
   * 获取会话过期时间（毫秒时间戳）
   */
  private getSessionExpireTime(): number | null {
    const cookies = document.cookie.split(';');

    for (const cookie of cookies) {
      const [name, value] = cookie.trim().split('=');

      if (name === 'session_expire_at') {
        const timestamp = parseInt(value, 10);
        return timestamp * 1000; // 转换为毫秒
      }
    }

    return null;
  }

  /**
   * 处理用户活动
   */
  private handleUserActivity = () => {
    this.runtime.markActivity();
  };

  /**
   * 手动刷新会话（供外部调用）
   */
  async manualRefresh(): Promise<boolean> {
    return this.runtime.manualRefresh();
  }
}

// 导出单例
export const sessionManager = new SessionManager();
