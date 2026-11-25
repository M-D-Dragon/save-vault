import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";
import { tr } from "./i18n";

export const cn = (...inputs: ClassValue[]) => twMerge(clsx(inputs));

export function hashString(s: string): number {
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) >>> 0;
  return h;
}

export const errMsg = (e: unknown): string => {
  const raw = typeof e === "string" ? e : e instanceof Error ? e.message : tr("common.unexpectedError");
  const match = /^\[CODE:([A-Z0-9_]+)\]\s*(.*)$/s.exec(raw);
  if (match) {
    const key = `err.${match[1]}` as Parameters<typeof tr>[0];
    const translated = tr(key);
    if (translated && translated !== key) {
      return match[2] ? `${translated} (${match[2]})` : translated;
    }
  }
  return raw;
};
