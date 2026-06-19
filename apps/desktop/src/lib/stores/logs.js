import { derived, writable } from "svelte/store";

/** @typedef {{ tsUnixMs: number, level: string, message: string }} LogEntry */

/** @type {import('svelte/store').Writable<LogEntry[]>} */
export const logEntries = writable([]);

/** @type {import('svelte/store').Writable<string>} */
export const logLevelFilter = writable("all");

/** @param {LogEntry[]} entries */
export function setLogs(entries) {
  logEntries.set(entries);
}

/** @param {LogEntry} entry */
export function pushLog(entry) {
  logEntries.update((list) => [...list, entry]);
}

export function clearLogsLocal() {
  logEntries.set([]);
}

/** @param {string} level */
function matchesFilter(level, filter) {
  if (filter === "all") return true;
  return (level || "info").toLowerCase() === filter.toLowerCase();
}

export const filteredLogs = derived(
  [logEntries, logLevelFilter],
  ([$entries, $filter]) =>
    $entries.filter((e) => matchesFilter(e.level, $filter)),
);
