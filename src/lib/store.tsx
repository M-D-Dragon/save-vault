import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { toast } from "sonner";
import * as api from "./api";
import { errMsg } from "./utils";
import { tr } from "./i18n";

export type Page = "dashboard" | "games" | "backups" | "editor" | "settings";

export type DefaultEditorTab = "auto" | "quick" | "fields";

export interface Settings {
  backupBeforeEdit: boolean;
  /** 0 = illimité */
  maxBackups: number;
  customPaths: string[];
  steamCoversEnabled: boolean;
  defaultEditorTab: DefaultEditorTab;
}

const DEFAULTS: Settings = {
  backupBeforeEdit: true,
  maxBackups: 20,
  customPaths: [],
  steamCoversEnabled: true,
  defaultEditorTab: "auto",
};
const KEY = "savevault.settings";

function loadSettings(): Settings {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}

const GAMES_CACHE_KEY = "savevault.games_cache";

function loadCachedGames(): api.DetectedGame[] {
  try {
    const raw = localStorage.getItem(GAMES_CACHE_KEY);
    return raw ? JSON.parse(raw) : [];
  } catch {
    return [];
  }
}

interface Ctx {
  games: api.DetectedGame[];
  scanning: boolean;
  rescan: () => Promise<void>;
  page: Page;
  setPage: (p: Page) => void;
  editorGameId: string | null;
  openEditor: (gameId: string | null) => void;
  settings: Settings;
  updateSettings: (patch: Partial<Settings>) => void;
  resetSettings: () => void;
  backupGame: (game: api.DetectedGame, label?: string) => Promise<boolean>;
}

const AppContext = createContext<Ctx | null>(null);

export function useApp() {
  const ctx = useContext(AppContext);
  if (!ctx) throw new Error("useApp doit être utilisé dans <AppProvider>");
  return ctx;
}

export function AppProvider({ children }: { children: ReactNode }) {
  const [games, setGames] = useState<api.DetectedGame[]>(loadCachedGames);
  const [scanning, setScanning] = useState(() => loadCachedGames().length === 0);
  const [page, setPage] = useState<Page>("dashboard");
  const [editorGameId, setEditorGameId] = useState<string | null>(null);
  const [settings, setSettings] = useState<Settings>(loadSettings);

  const rescan = useCallback(async () => {
    setScanning(true);
    try {
      const data = await api.scanGames(settings.customPaths);
      setGames(data);
      try { localStorage.setItem(GAMES_CACHE_KEY, JSON.stringify(data)); } catch {}
    } catch (e) {
      toast.error(tr("toast.scanFailed"), { description: errMsg(e) });
    } finally {
      setScanning(false);
    }
  }, [settings.customPaths]);

  useEffect(() => {
    void rescan();
  }, [rescan]);

  const updateSettings = useCallback((patch: Partial<Settings>) => {
    setSettings((prev) => {
      const next = { ...prev, ...patch };
      try {
        localStorage.setItem(KEY, JSON.stringify(next));
      } catch {
        /* stockage indisponible : les réglages restent valables pour la session */
      }
      if (typeof patch.steamCoversEnabled === "boolean" && typeof window !== "undefined") {
        window.dispatchEvent(new CustomEvent("savevault:steam-covers"));
      }
      return next;
    });
  }, []);

  const resetSettings = useCallback(() => {
    setSettings(DEFAULTS);
    try {
      localStorage.setItem(KEY, JSON.stringify(DEFAULTS));
    } catch {}
    if (typeof window !== "undefined") {
      window.dispatchEvent(new CustomEvent("savevault:steam-covers"));
    }
  }, []);

  const backupGame = useCallback(
    async (game: api.DetectedGame, label = "manuel") => {
      try {
        const info = await api.createBackup(game, label, settings.maxBackups);
        toast.success(tr("toast.backupCreated"), { description: `${game.name} · ${info.id.replace(".zip", "")}` });
        return true;
      } catch (e) {
        toast.error(tr("toast.backupFailed"), { description: errMsg(e) });
        return false;
      }
    },
    [settings.maxBackups],
  );

  const openEditor = useCallback((gameId: string | null) => {
    setEditorGameId(gameId);
    setPage("editor");
  }, []);

  const value = useMemo<Ctx>(
    () => ({ games, scanning, rescan, page, setPage, editorGameId, openEditor, settings, updateSettings, resetSettings, backupGame }),
    [games, scanning, rescan, page, editorGameId, openEditor, settings, updateSettings, resetSettings, backupGame],
  );
  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}
