import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";

export type ThemeMode = "system" | "dark" | "light";
export type ResolvedMode = "dark" | "light";

/** Triplets "r g b" : ils alimentent les variables CSS et gardent le support de l'opacité Tailwind (bg-accent/20). */
interface Tones {
  accent: string;
  soft: string;
  accent2: string;
  strong: string;
}
interface Palette {
  id: string;
  dark: Tones;
  light: Tones;
}

export const PALETTES: Palette[] = [
  {
    id: "violet",
    dark: { accent: "139 92 246", soft: "167 139 250", accent2: "34 211 238", strong: "109 63 224" },
    light: { accent: "124 58 237", soft: "109 40 217", accent2: "8 145 178", strong: "91 33 182" },
  },
  {
    id: "blue",
    dark: { accent: "59 130 246", soft: "96 165 250", accent2: "45 212 191", strong: "37 99 235" },
    light: { accent: "37 99 235", soft: "29 78 216", accent2: "13 148 136", strong: "30 64 175" },
  },
  {
    id: "emerald",
    dark: { accent: "5 150 105", soft: "52 211 153", accent2: "163 230 53", strong: "4 120 87" },
    light: { accent: "5 150 105", soft: "4 120 87", accent2: "101 163 13", strong: "6 95 70" },
  },
  {
    id: "rose",
    dark: { accent: "244 63 94", soft: "251 113 133", accent2: "251 191 36", strong: "225 29 72" },
    light: { accent: "225 29 72", soft: "190 18 60", accent2: "217 119 6", strong: "159 18 57" },
  },
  {
    id: "amber",
    dark: { accent: "217 119 6", soft: "251 191 36", accent2: "244 63 94", strong: "180 83 9" },
    light: { accent: "217 119 6", soft: "180 83 9", accent2: "225 29 72", strong: "146 64 14" },
  },
  {
    id: "fuchsia",
    dark: { accent: "192 38 211", soft: "232 121 249", accent2: "96 165 250", strong: "162 28 175" },
    light: { accent: "192 38 211", soft: "162 28 175", accent2: "37 99 235", strong: "134 25 143" },
  },
];

interface ThemeState {
  mode: ThemeMode;
  accent: string;
}

const KEY = "savevault.theme";
const DEFAULT: ThemeState = { mode: "system", accent: "violet" };

export function loadTheme(): ThemeState {
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<ThemeState>;
    const mode: ThemeMode = raw.mode === "dark" || raw.mode === "light" || raw.mode === "system" ? raw.mode : DEFAULT.mode;
    const accent = PALETTES.some((p) => p.id === raw.accent) ? (raw.accent as string) : DEFAULT.accent;
    return { mode, accent };
  } catch {
    return DEFAULT;
  }
}

const systemPrefersDark = () =>
  typeof window === "undefined" || !window.matchMedia ? true : window.matchMedia("(prefers-color-scheme: dark)").matches;

export const resolveMode = (mode: ThemeMode): ResolvedMode =>
  mode === "system" ? (systemPrefersDark() ? "dark" : "light") : mode;

/** Écrit les variables CSS et les classes sur <html>. Appelé aussi avant le premier rendu (main.tsx) pour éviter tout flash. */
export function applyTheme(state: ThemeState): ResolvedMode {
  const resolved = resolveMode(state.mode);
  const root = document.documentElement;
  const palette = PALETTES.find((p) => p.id === state.accent) ?? PALETTES[0];
  const tones = palette[resolved];
  root.classList.toggle("dark", resolved === "dark");
  root.classList.toggle("light", resolved === "light");
  root.style.setProperty("--accent", tones.accent);
  root.style.setProperty("--accent-soft", tones.soft);
  root.style.setProperty("--accent-2", tones.accent2);
  root.style.setProperty("--accent-strong", tones.strong);
  return resolved;
}

interface Ctx extends ThemeState {
  resolved: ResolvedMode;
  setMode: (m: ThemeMode) => void;
  setAccent: (id: string) => void;
  /** Bascule clair ↔ sombre (sort du mode « système »). */
  toggleMode: () => void;
}

const ThemeContext = createContext<Ctx | null>(null);

export function useTheme() {
  const ctx = useContext(ThemeContext);
  if (!ctx) throw new Error("useTheme doit être utilisé dans <ThemeProvider>");
  return ctx;
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [state, setState] = useState<ThemeState>(loadTheme);
  const [resolved, setResolved] = useState<ResolvedMode>(() => resolveMode(state.mode));

  // Applique le thème à chaque changement, et suit le réglage du système en mode « auto ».
  useEffect(() => {
    setResolved(applyTheme(state));
    try {
      localStorage.setItem(KEY, JSON.stringify(state));
    } catch {
      /* stockage indisponible : le thème reste valable pour la session */
    }
    if (state.mode !== "system" || !window.matchMedia) return;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => setResolved(applyTheme(state));
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, [state]);

  const setMode = useCallback((mode: ThemeMode) => setState((s) => ({ ...s, mode })), []);
  const setAccent = useCallback((accent: string) => setState((s) => ({ ...s, accent })), []);
  const toggleMode = useCallback(
    () => setState((s) => ({ ...s, mode: resolveMode(s.mode) === "dark" ? "light" : "dark" })),
    [],
  );

  const value = useMemo<Ctx>(
    () => ({ ...state, resolved, setMode, setAccent, toggleMode }),
    [state, resolved, setMode, setAccent, toggleMode],
  );
  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}
