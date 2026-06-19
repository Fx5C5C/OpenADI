import { invoke } from "@tauri-apps/api/core";

/** @type {() => boolean} */
export function isTauri() {
  return Boolean(window.__TAURI_INTERNALS__ || window.__TAURI__);
}

/**
 * @template T
 * @param {string} cmd
 * @param {Record<string, unknown>} [payload]
 * @returns {Promise<T>}
 */
export async function invokeSafe(cmd, payload = {}) {
  if (!isTauri()) {
    throw new Error(
      "Tauri runtime not available. Start the app with npm run tauri:dev.",
    );
  }
  return invoke(cmd, payload);
}
