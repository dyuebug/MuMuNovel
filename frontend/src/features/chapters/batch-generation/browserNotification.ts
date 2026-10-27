export type ChapterBatchNotificationType = 'success' | 'error' | 'info';

export type ChapterBatchBrowserNotifier = (
  title: string,
  body: string,
  type?: ChapterBatchNotificationType,
) => void;

interface BrowserNotificationInstance {
  close: () => void;
  onclick: ((event: Event) => void) | null;
}

interface BrowserNotificationApi {
  readonly permission: NotificationPermission;
  create: (title: string, options: NotificationOptions) => BrowserNotificationInstance;
  requestPermission: () => Promise<NotificationPermission>;
}

export interface ChapterBatchBrowserNotificationDependencies {
  getNotificationApi: () => BrowserNotificationApi | null;
  focusWindow: () => void;
  scheduleClose: (callback: () => void, delayMs: number) => void;
  reportError: (error: unknown) => void;
}

const buildBrowserNotificationApi = (): BrowserNotificationApi | null => {
  if (typeof window === 'undefined' || !('Notification' in window)) {
    return null;
  }

  return {
    get permission() {
      return window.Notification.permission;
    },
    create: (title, options) => new window.Notification(title, options),
    requestPermission: () => window.Notification.requestPermission(),
  };
};

const defaultDependencies: ChapterBatchBrowserNotificationDependencies = {
  getNotificationApi: buildBrowserNotificationApi,
  focusWindow: () => window.focus(),
  scheduleClose: (callback, delayMs) => {
    window.setTimeout(callback, delayMs);
  },
  reportError: (error) => {
    console.error('Failed to show batch generation browser notification.', error);
  },
};

const notificationIconByType: Record<ChapterBatchNotificationType, string> = {
  success: '/logo.svg',
  error: '/favicon.ico',
  info: '/logo.svg',
};

export const createChapterBatchBrowserNotifier = (
  dependencies: ChapterBatchBrowserNotificationDependencies = defaultDependencies,
): ChapterBatchBrowserNotifier => {
  const showGrantedNotification = (
    api: BrowserNotificationApi,
    title: string,
    body: string,
    type: ChapterBatchNotificationType,
  ) => {
    const notification = api.create(title, {
      body,
      icon: notificationIconByType[type],
      badge: '/favicon.ico',
      tag: 'batch-generation',
      requireInteraction: false,
      silent: false,
    });

    notification.onclick = () => {
      dependencies.focusWindow();
      notification.close();
    };
    dependencies.scheduleClose(() => notification.close(), 5_000);
  };

  return (title, body, type = 'info') => {
    const api = dependencies.getNotificationApi();
    if (!api || api.permission === 'denied') {
      return;
    }

    if (api.permission === 'granted') {
      try {
        showGrantedNotification(api, title, body, type);
      } catch (error) {
        dependencies.reportError(error);
      }
      return;
    }

    void api.requestPermission()
      .then((permission) => {
        if (permission === 'granted') {
          showGrantedNotification(api, title, body, type);
        }
      })
      .catch(dependencies.reportError);
  };
};
