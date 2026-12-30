/** v0.1.21 — UI i18n: English keys (rule 16 of AGENTS.md). The local app
 * catalogue was consolidated to English: keys map to themselves, so an
 * absent key degrades to plain English without blocking. The Locale type and
 * the stored `tg-locale` preference are kept for compatibility. */
export type Locale = "en" | "fr";

const catalog: Record<string, Partial<Record<Locale, string>>> = {};

export function currentLocale(): Locale {
  try {
    return (localStorage.getItem("tg-locale") as Locale) || "en";
  } catch {
    return "en";
  }
}

export function t(key: string): string {
  const loc = currentLocale();
  return catalog[key]?.[loc] ?? key;
}
