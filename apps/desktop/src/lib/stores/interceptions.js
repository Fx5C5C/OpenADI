import { derived, writable } from "svelte/store";

/**
 * @typedef {'pending' | 'forwarded' | 'aborted' | 'allowed'} InterceptionStatus
 *
 * @typedef {{
 *   id: string;
 *   decisionId: string;
 *   reason: string;
 *   categories: string[];
 *   host: string;
 *   method: string;
 *   path: string;
 *   status: InterceptionStatus;
 *   tsMs: number;
 * }} Interception
 */

/** @type {import('svelte/store').Writable<Interception[]>} */
export const interceptions = writable([]);

let counter = 0;

/** @param {{ decisionId: string; reason: string; categories: string[]; host: string; method: string; path: string }} ev */
export function addInterception(ev) {
  const entry = {
    id: `i-${Date.now()}-${++counter}`,
    decisionId: ev.decisionId ?? "",
    reason: ev.reason ?? "",
    categories: ev.categories ?? [],
    host: ev.host ?? "",
    method: ev.method ?? "",
    path: ev.path ?? "",
    status: /** @type {InterceptionStatus} */ ("pending"),
    tsMs: Date.now(),
  };
  interceptions.update((list) => [entry, ...list]);
  return entry;
}

/**
 * @param {string} key  decisionId or internal id
 * @param {InterceptionStatus} status
 */
export function resolveInterception(key, status) {
  interceptions.update((list) =>
    list.map((e) =>
      e.decisionId === key || e.id === key ? { ...e, status } : e,
    ),
  );
}

export function clearResolved() {
  interceptions.update((list) => list.filter((e) => e.status === "pending"));
}

export const pendingInterceptions = derived(interceptions, ($list) =>
  $list.filter((e) => e.status === "pending"),
);

export const pendingCount = derived(pendingInterceptions, ($p) => $p.length);
