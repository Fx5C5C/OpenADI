import en from "../i18n/en.json";
import de from "../i18n/de.json";

const catalogs = { en, de };

/** @returns {Record<string, string>} */
export function loadCatalog() {
  const lang = navigator.language?.toLowerCase().startsWith("de") ? "de" : "en";
  return catalogs[lang] ?? en;
}

/**
 * @param {Record<string, string>} catalog
 * @param {string} key
 * @param {string} [fallback]
 */
export function t(catalog, key, fallback = "") {
  return catalog[key] ?? fallback;
}
