import { invokeSafe } from "./tauri.js";

export async function openNotificationSettingsOs() {
  await invokeSafe("open_notification_settings");
}

/** @returns {'unsupported' | 'default' | 'granted' | 'denied'} */
export function getNotificationPermission() {
  if (typeof Notification === "undefined") return "unsupported";
  return /** @type {'default' | 'granted' | 'denied'} */ (Notification.permission);
}

/**
 * @returns {Promise<'unsupported' | 'default' | 'granted' | 'denied'>}
 */
export async function requestNotificationPermission() {
  if (typeof Notification === "undefined") return "unsupported";
  try {
    const r = await Notification.requestPermission();
    return /** @type {'default' | 'granted' | 'denied'} */ (r);
  } catch {
    return "denied";
  }
}
