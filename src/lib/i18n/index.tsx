import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";
import { fr, type Dict, type Key } from "./fr";
import { en } from "./en";
import { es } from "./es";
import { de } from "./de";
import { ptBR } from "./pt-BR";
import { ja } from "./ja";
import { zh } from "./zh";
import { ar } from "./ar";

export type { Dict, Key };

export type Lang = "fr" | "en" | "ar" | "pt-BR" | "es" | "de" | "ja" | "zh";

/** Abréviations et noms natifs (non traduits). */
export const LANGUAGES: { id: Lang; label: string; flag: string }[] = [
  { id: "fr", label: "Français", flag: "FR" },
  { id: "en", label: "English", flag: "EN" },
  { id: "ar", label: "العربية", flag: "AR" },
  { id: "pt-BR", label: "Português", flag: "PT" },
  { id: "es", label: "Español", flag: "ES" },
  { id: "de", label: "Deutsch", flag: "DE" },
  { id: "ja", label: "日本語", flag: "JA" },
  { id: "zh", label: "简体中文", flag: "ZH" },
];

const LOCALES: Record<Lang, string> = {
  fr: "fr-FR",
  en: "en-US",
  ar: "ar-SA",
  "pt-BR": "pt-BR",
  es: "es-ES",
  de: "de-DE",
  ja: "ja-JP",
  zh: "zh-CN",
};

const DICTS: Record<Lang, Dict> = { fr, en, ar, "pt-BR": ptBR, es, de, ja, zh };

/** Clés utilisables avec t() : les variantes de pluriel (.one/.other) sont regroupées sous leur base. */
type Base<K extends string> = K extends `${infer B}.one` ? B : K extends `${infer B}.other` ? B : K;
export type TKey = Base<Key>;
export type Params = Record<string, string | number>;

/* -------------------------------------------------------------------------- */
/*  Langue courante (module) : permet aux helpers hors composants (toasts,     */
/*  formatage) de traduire sans passer par un hook.                            */
/* -------------------------------------------------------------------------- */

const KEY = "savevault.lang";

function detectLang(): Lang {
  try {
    const saved = localStorage.getItem(KEY);
    if (saved && saved in DICTS) return saved as Lang;
  } catch {
    /* stockage indisponible */
  }
  const nav = (typeof navigator !== "undefined" ? navigator.language : "en").slice(0, 2).toLowerCase();
  if (nav === "fr") return "fr";
  if (nav === "ar") return "ar";
  if (nav === "pt") return "pt-BR";
  if (nav === "es") return "es";
  if (nav === "de") return "de";
  if (nav === "ja") return "ja";
  if (nav === "zh") return "zh";
  return "en";
}

function applyDocumentLang(l: Lang) {
  if (typeof document === "undefined") return;
  document.documentElement.lang = l;
  document.documentElement.dir = l === "ar" ? "rtl" : "ltr";
}

let current: Lang = detectLang();
applyDocumentLang(current);

function translate(lang: Lang, key: TKey, params?: Params): string {
  const dict = DICTS[lang];
  let raw: string | undefined;
  if (params && typeof params.count === "number") {
    const rule = new Intl.PluralRules(LOCALES[lang]).select(params.count);
    raw = dict[`${key}.${rule}` as Key] ?? dict[`${key}.other` as Key];
  }
  raw ??= dict[key as Key] ?? fr[key as Key] ?? key;
  return raw.replace(/\{(\w+)\}/g, (_, name: string) => String(params?.[name] ?? `{${name}}`));
}

/** Traduction hors composant (toasts, messages d'erreur). Dans un composant, préférez useI18n().t pour re-rendre au changement de langue. */
export const tr = (key: TKey, params?: Params) => translate(current, key, params);

export const currentLang = () => current;

/* ------------------------------- Formatage -------------------------------- */

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} ${tr("units.b")}`;
  const units = [tr("units.kb"), tr("units.mb"), tr("units.gb")];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  const n = new Intl.NumberFormat(LOCALES[current], { maximumFractionDigits: v < 10 ? 1 : 0 }).format(v);
  return `${n} ${units[i]}`;
}

/** Date relative dans la langue courante, à partir d'un timestamp Unix (secondes). */
export function timeAgo(unixSecs: number | null | undefined): string {
  if (!unixSecs) return tr("common.never");
  const diff = unixSecs - Date.now() / 1000;
  const rtf = new Intl.RelativeTimeFormat(LOCALES[current], { numeric: "auto" });
  const steps: [Intl.RelativeTimeFormatUnit, number][] = [
    ["year", 31536000],
    ["month", 2592000],
    ["day", 86400],
    ["hour", 3600],
    ["minute", 60],
  ];
  for (const [unit, secs] of steps) {
    if (Math.abs(diff) >= secs) return rtf.format(Math.round(diff / secs), unit);
  }
  return tr("common.justNow");
}

export function formatDateTime(unixSecs: number): string {
  return new Date(unixSecs * 1000).toLocaleString(LOCALES[current], {
    day: "2-digit",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/** Libellé d'un backup : les étiquettes connues sont traduites, les autres sont affichées telles quelles (tirets → espaces). */
export function backupLabel(label: string): string {
  switch (label) {
    case "manuel":
      return tr("label.manual");
    case "avant-edition":
      return tr("label.beforeEdit");
    case "avant-remplacement":
      return tr("label.beforeReplace");
    case "avant-suppression":
      return tr("label.beforeDelete");
    case "avant-suppression-fichier":
      return tr("label.beforeDeleteFile");
    default:
      return label.replace(/-/g, " ");
  }
}

/* -------------------------------- Provider -------------------------------- */

interface Ctx {
  lang: Lang;
  setLang: (l: Lang) => void;
  t: (key: TKey, params?: Params) => string;
}

const I18nContext = createContext<Ctx | null>(null);

export function useI18n() {
  const ctx = useContext(I18nContext);
  if (!ctx) throw new Error("useI18n doit être utilisé dans <I18nProvider>");
  return ctx;
}

export function I18nProvider({ children }: { children: ReactNode }) {
  const [lang, setLangState] = useState<Lang>(current);

  const setLang = useCallback((l: Lang) => {
    current = l; // avant le re-rendu, pour que les helpers de formatage voient déjà la nouvelle langue
    applyDocumentLang(l);
    try {
      localStorage.setItem(KEY, l);
    } catch {
      /* stockage indisponible : la langue reste valable pour la session */
    }
    setLangState(l);
  }, []);

  const value = useMemo<Ctx>(
    () => ({ lang, setLang, t: (key, params) => translate(lang, key, params) }),
    [lang, setLang],
  );
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}
