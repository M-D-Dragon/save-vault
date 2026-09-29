import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";
import { tr } from "./i18n";

export const cn = (...inputs: ClassValue[]) => twMerge(clsx(inputs));

export function hashString(s: string): number {
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) >>> 0;
  return h;
}

export const errMsg = (e: unknown): string =>
  typeof e === "string" ? e : e instanceof Error ? e.message : tr("common.unexpectedError");
