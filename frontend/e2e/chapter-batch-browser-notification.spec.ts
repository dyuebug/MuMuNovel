import { expect, test } from '@playwright/test';

import {
  createChapterBatchBrowserNotifier,
  type ChapterBatchBrowserNotificationDependencies,
} from '../src/features/chapters/batch-generation/browserNotification';

const createFixture = (initialPermission: NotificationPermission) => {
  let permission = initialPermission;
  let clickHandler: ((event: Event) => void) | null = null;
  const calls: string[] = [];
  const closeDelays: number[] = [];
  const errors: unknown[] = [];
  let scheduledClose: (() => void) | null = null;
  let resolvePermission: ((permission: NotificationPermission) => void) | null = null;

  const dependencies: ChapterBatchBrowserNotificationDependencies = {
    getNotificationApi: () => ({
      get permission() {
        return permission;
      },
      create: (title, options) => {
        calls.push(`create:${title}:${options.body}:${options.icon}:${options.tag}`);
        return {
          close: () => calls.push('close'),
          get onclick() {
            return clickHandler;
          },
          set onclick(handler) {
            clickHandler = handler;
          },
        };
      },
      requestPermission: () => {
        calls.push('request-permission');
        return new Promise((resolve) => {
          resolvePermission = resolve;
        });
      },
    }),
    focusWindow: () => calls.push('focus'),
    scheduleClose: (callback, delayMs) => {
      closeDelays.push(delayMs);
      scheduledClose = callback;
    },
    reportError: (error) => errors.push(error),
  };

  return {
    calls,
    closeDelays,
    dependencies,
    errors,
    click: () => clickHandler?.(new Event('click')),
    grantPermission: () => {
      permission = 'granted';
      resolvePermission?.('granted');
    },
    runScheduledClose: () => scheduledClose?.(),
  };
};

test.describe('chapter batch browser notification', () => {
  test('does nothing when browser notifications are unavailable', () => {
    const calls: string[] = [];
    const notify = createChapterBatchBrowserNotifier({
      getNotificationApi: () => null,
      focusWindow: () => calls.push('focus'),
      scheduleClose: () => calls.push('schedule'),
      reportError: () => calls.push('error'),
    });

    notify('完成', '正文已更新', 'success');

    expect(calls).toEqual([]);
  });

  test('creates, focuses, and closes an already granted notification', () => {
    const fixture = createFixture('granted');
    const notify = createChapterBatchBrowserNotifier(fixture.dependencies);

    notify('批量生成完成', '项目《测试项目》已完成', 'success');

    expect(fixture.calls).toEqual([
      'create:批量生成完成:项目《测试项目》已完成:/logo.svg:batch-generation',
    ]);
    expect(fixture.closeDelays).toEqual([5_000]);

    fixture.click();
    fixture.runScheduledClose();

    expect(fixture.calls).toEqual([
      'create:批量生成完成:项目《测试项目》已完成:/logo.svg:batch-generation',
      'focus',
      'close',
      'close',
    ]);
  });

  test('requests permission once and creates one notification after permission is granted', async () => {
    const fixture = createFixture('default');
    const notify = createChapterBatchBrowserNotifier(fixture.dependencies);

    notify('批量生成失败', '请检查失败章节', 'error');
    expect(fixture.calls).toEqual(['request-permission']);

    fixture.grantPermission();
    await Promise.resolve();

    expect(fixture.calls).toEqual([
      'request-permission',
      'create:批量生成失败:请检查失败章节:/favicon.ico:batch-generation',
    ]);
    expect(fixture.closeDelays).toEqual([5_000]);
  });

  test('does not request permission or create a notification after denial', () => {
    const fixture = createFixture('denied');
    const notify = createChapterBatchBrowserNotifier(fixture.dependencies);

    notify('批量生成完成', '正文已更新');

    expect(fixture.calls).toEqual([]);
    expect(fixture.closeDelays).toEqual([]);
  });

  test('reports a permission request failure without creating a notification', async () => {
    const error = new Error('permission unavailable');
    const errors: unknown[] = [];
    const notify = createChapterBatchBrowserNotifier({
      getNotificationApi: () => ({
        permission: 'default',
        create: () => {
          throw new Error('notification must not be created');
        },
        requestPermission: () => Promise.reject(error),
      }),
      focusWindow: () => undefined,
      scheduleClose: () => undefined,
      reportError: (reportedError) => errors.push(reportedError),
    });

    notify('批量生成完成', '正文已更新');
    await Promise.resolve();
    await Promise.resolve();

    expect(errors).toEqual([error]);
  });

  test('reports notification construction failures', () => {
    const error = new Error('notification construction failed');
    const errors: unknown[] = [];
    const notify = createChapterBatchBrowserNotifier({
      getNotificationApi: () => ({
        permission: 'granted',
        create: () => {
          throw error;
        },
        requestPermission: async () => 'granted',
      }),
      focusWindow: () => undefined,
      scheduleClose: () => undefined,
      reportError: (reportedError) => errors.push(reportedError),
    });

    notify('批量生成失败', '请检查失败章节', 'error');

    expect(errors).toEqual([error]);
  });
});
