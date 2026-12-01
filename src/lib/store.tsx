import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { toast } from "sonner";
import * as api from "./api";
import { errMsg } from "./utils";
import { tr } from "./i18n";

export type Page = "dashboard" | "games" | "media" | "backups" | "editor" | "settings";

export type DefaultEditorTab = "auto" | "quick" | "fields";
export type MediaScope = "gamesOnly" | "allMedia";
export type UpdateChannel = "stable" | "night";

export interface MediaAlbum {
  id: string;
  name: string;
  itemIds: string[];
  createdAt: number;
}

export interface Settings {
  backupBeforeEdit: boolean;
  /** 0 = illimité */
  maxBackups: number;
  customPaths: string[];
  mediaDirs: string[];
  mediaScope: MediaScope;
  favoriteGameIds: string[];
  favoriteMediaIds: string[];
  mediaAlbums: MediaAlbum[];
  gameTags: Record<string, string[]>;
  customCovers: Record<string, string>;
  cloudMirrorDir: string;
  savedCryptoSpecs: Record<string, api.DecryptSpec>;
  steamCoversEnabled: boolean;
  defaultEditorTab: DefaultEditorTab;
  updateChannel: UpdateChannel;
  autoCheckUpdates: boolean;
}

const DEFAULTS: Settings = {
  backupBeforeEdit: true,
  maxBackups: 20,
  customPaths: [],
  mediaDirs: [],
  mediaScope: "gamesOnly",
  favoriteGameIds: [],
  favoriteMediaIds: [],
  mediaAlbums: [],
  gameTags: {},
  customCovers: {},
  cloudMirrorDir: "",
  savedCryptoSpecs: {},
  steamCoversEnabled: true,
  defaultEditorTab: "auto",
  updateChannel: "stable",
  autoCheckUpdates: true,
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
  runningHints: string[];
  scanning: boolean;
  rescan: () => Promise<void>;
  page: Page;
  setPage: (p: Page) => void;
  editorGameId: string | null;
  openEditor: (gameId: string | null) => void;
  settings: Settings;
  updateSettings: (patch: Partial<Settings>) => void;
  resetSettings: () => void;
  toggleFavoriteGame: (gameId: string) => void;
  toggleFavoriteMedia: (mediaId: string) => void;
  createMediaAlbum: (name: string) => MediaAlbum;
  renameMediaAlbum: (albumId: string, name: string) => void;
  deleteMediaAlbum: (albumId: string) => void;
  toggleMediaInAlbum: (albumId: string, mediaId: string) => void;
  toggleGameTag: (gameId: string, tag: string) => void;
  setCustomCover: (gameId: string, path: string | null) => void;
  saveCryptoSpec: (key: string, spec: api.DecryptSpec) => void;
  deleteCryptoSpec: (key: string) => void;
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
  const [runningHints, setRunningHints] = useState<string[]>([]);
  const [scanning, setScanning] = useState(() => loadCachedGames().length === 0);
  const [page, setPage] = useState<Page>("dashboard");
  const [editorGameId, setEditorGameId] = useState<string | null>(null);
  const [settings, setSettings] = useState<Settings>(loadSettings);

  const rescan = useCallback(async () => {
    setScanning(true);
    try {
      const [data, procs] = await Promise.all([
        api.scanGames(settings.customPaths),
        api.getRunningProcesses().catch(() => [] as string[]),
      ]);
      setGames(data);
      setRunningHints(procs);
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

  const persist = (next: Settings) => {
    try {
      localStorage.setItem(KEY, JSON.stringify(next));
    } catch {}
  };

  const updateSettings = useCallback((patch: Partial<Settings>) => {
    setSettings((prev) => {
      const next = { ...prev, ...patch };
      persist(next);
      if (typeof patch.steamCoversEnabled === "boolean" && typeof window !== "undefined") {
        window.dispatchEvent(new CustomEvent("savevault:steam-covers"));
      }
      return next;
    });
  }, []);

  const resetSettings = useCallback(() => {
    setSettings(DEFAULTS);
    persist(DEFAULTS);
    if (typeof window !== "undefined") {
      window.dispatchEvent(new CustomEvent("savevault:steam-covers"));
    }
  }, []);

  const toggleFavoriteGame = useCallback((gameId: string) => {
    setSettings((prev) => {
      const cur = prev.favoriteGameIds ?? [];
      const nextFavs = cur.includes(gameId) ? cur.filter((id) => id !== gameId) : [...cur, gameId];
      const next = { ...prev, favoriteGameIds: nextFavs };
      persist(next);
      return next;
    });
  }, []);

  const toggleFavoriteMedia = useCallback((mediaId: string) => {
    setSettings((prev) => {
      const cur = prev.favoriteMediaIds ?? [];
      const nextFavs = cur.includes(mediaId) ? cur.filter((id) => id !== mediaId) : [...cur, mediaId];
      const next = { ...prev, favoriteMediaIds: nextFavs };
      persist(next);
      return next;
    });
  }, []);

  const createMediaAlbum = useCallback((name: string): MediaAlbum => {
    const album: MediaAlbum = {
      id: `alb-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      name: name.trim(),
      itemIds: [],
      createdAt: Math.floor(Date.now() / 1000),
    };
    setSettings((prev) => {
      const next = { ...prev, mediaAlbums: [...(prev.mediaAlbums ?? []), album] };
      persist(next);
      return next;
    });
    return album;
  }, []);

  const renameMediaAlbum = useCallback((albumId: string, name: string) => {
    setSettings((prev) => {
      const next = {
        ...prev,
        mediaAlbums: (prev.mediaAlbums ?? []).map((a) =>
          a.id === albumId ? { ...a, name: name.trim() || a.name } : a,
        ),
      };
      persist(next);
      return next;
    });
  }, []);

  const deleteMediaAlbum = useCallback((albumId: string) => {
    setSettings((prev) => {
      const next = {
        ...prev,
        mediaAlbums: (prev.mediaAlbums ?? []).filter((a) => a.id !== albumId),
      };
      persist(next);
      return next;
    });
  }, []);

  const toggleMediaInAlbum = useCallback((albumId: string, mediaId: string) => {
    setSettings((prev) => {
      const next = {
        ...prev,
        mediaAlbums: (prev.mediaAlbums ?? []).map((a) => {
          if (a.id !== albumId) return a;
          const exists = a.itemIds.includes(mediaId);
          return {
            ...a,
            itemIds: exists ? a.itemIds.filter((id) => id !== mediaId) : [...a.itemIds, mediaId],
          };
        }),
      };
      persist(next);
      return next;
    });
  }, []);

  const toggleGameTag = useCallback((gameId: string, tag: string) => {
    const clean = tag.trim();
    if (!clean) return;
    setSettings((prev) => {
      const curMap = prev.gameTags ?? {};
      const cur = curMap[gameId] ?? [];
      const nextTags = cur.includes(clean) ? cur.filter((t) => t !== clean) : [...cur, clean];
      const copy = { ...curMap };
      if (nextTags.length === 0) delete copy[gameId];
      else copy[gameId] = nextTags;
      const next = { ...prev, gameTags: copy };
      persist(next);
      return next;
    });
  }, []);

  const setCustomCover = useCallback((gameId: string, path: string | null) => {
    setSettings((prev) => {
      const copy = { ...(prev.customCovers ?? {}) };
      if (!path) delete copy[gameId];
      else copy[gameId] = path;
      const next = { ...prev, customCovers: copy };
      persist(next);
      return next;
    });
  }, []);

  const saveCryptoSpec = useCallback((key: string, spec: api.DecryptSpec) => {
    setSettings((prev) => {
      const next = {
        ...prev,
        savedCryptoSpecs: { ...(prev.savedCryptoSpecs ?? {}), [key]: spec },
      };
      persist(next);
      return next;
    });
  }, []);

  const deleteCryptoSpec = useCallback((key: string) => {
    setSettings((prev) => {
      const copy = { ...(prev.savedCryptoSpecs ?? {}) };
      delete copy[key];
      const next = { ...prev, savedCryptoSpecs: copy };
      persist(next);
      return next;
    });
  }, []);

  const backupGame = useCallback(
    async (game: api.DetectedGame, label = "manuel") => {
      try {
        const mirror = settings.cloudMirrorDir?.trim() ? settings.cloudMirrorDir.trim() : undefined;
        const info = await api.createBackup(game, label, settings.maxBackups, mirror);
        toast.success(tr("toast.backupCreated"), { description: `${game.name} · ${info.id.replace(".zip", "")}` });
        return true;
      } catch (e) {
        toast.error(tr("toast.backupFailed"), { description: errMsg(e) });
        return false;
      }
    },
    [settings.maxBackups, settings.cloudMirrorDir],
  );

  const openEditor = useCallback((gameId: string | null) => {
    setEditorGameId(gameId);
    setPage("editor");
  }, []);

  const value = useMemo<Ctx>(
    () => ({
      games,
      runningHints,
      scanning,
      rescan,
      page,
      setPage,
      editorGameId,
      openEditor,
      settings,
      updateSettings,
      resetSettings,
      toggleFavoriteGame,
      toggleFavoriteMedia,
      createMediaAlbum,
      renameMediaAlbum,
      deleteMediaAlbum,
      toggleMediaInAlbum,
      toggleGameTag,
      setCustomCover,
      saveCryptoSpec,
      deleteCryptoSpec,
      backupGame,
    }),
    [
      games,
      runningHints,
      scanning,
      rescan,
      page,
      editorGameId,
      openEditor,
      settings,
      updateSettings,
      resetSettings,
      toggleFavoriteGame,
      toggleFavoriteMedia,
      createMediaAlbum,
      renameMediaAlbum,
      deleteMediaAlbum,
      toggleMediaInAlbum,
      toggleGameTag,
      setCustomCover,
      saveCryptoSpec,
      deleteCryptoSpec,
      backupGame,
    ],
  );
  return <AppContext.Provider value={value}>{children}</AppContext.Provider>;
}
