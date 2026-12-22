import { cloneboxApi } from '@/core/ipc/cloneboxApi';

export interface DesktopNotifyOptions {
  title: string;
  body?: string;
  route?: string;
}

/**
 * Fires a native OS desktop notification if the user has not disabled
 * `enableNotifications` in AppSettings. Never throws.
 */
export function sendDesktopNotificationIfEnabled(options: DesktopNotifyOptions): void {
  if (typeof cloneboxApi.getAppSettings !== 'function') {
    return;
  }
  void Promise.resolve(cloneboxApi.getAppSettings())
    .then((settings) => {
      if (!settings || settings.enableNotifications === false) {
        return;
      }
      if (typeof cloneboxApi.sendDesktopNotification !== 'function') {
        return;
      }
      return cloneboxApi.sendDesktopNotification({
        title: options.title,
        body: options.body ?? '',
        route: options.route,
      });
    })
    .catch(() => {
      // Silently ignore notification errors in browser/headless or when OS denies permission
    });
}
