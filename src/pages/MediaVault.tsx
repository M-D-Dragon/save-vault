import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Archive,
  ArrowLeft,
  Camera,
  Check,
  ChevronLeft,
  ChevronRight,
  Copy,
  ExternalLink,
  Film,
  FolderHeart,
  FolderOpen,
  FolderPlus,
  Gamepad2,
  Image as ImageIcon,
  Layers,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Search,
  Sparkles,
  Star,
  Trash2,
  Video,
  X,
} from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { formatBytes, formatDateTime, timeAgo, useI18n } from "@/lib/i18n";
import { useApp, type MediaAlbum } from "@/lib/store";
import { useSteamCoverUrls } from "@/lib/steam";
import { getCachedThumbnail } from "@/lib/thumbnails";
import { cn, errMsg } from "@/lib/utils";
import { Button } from "@/components/ui/button";

type ViewMode = "games" | "albums" | "favorites" | "all";
type MediaSort = "recent" | "name" | "count" | "size";
type TypeFilter = "all" | "image" | "video";

function sourceBadgeLabel(source: api.MediaSource): string {
  switch (source) {
    case "steam":
      return "Steam";
    case "nvidia":
      return "NVIDIA";
    case "xbox":
      return "Xbox";
    case "custom":
      return "Custom";
  }
}

function parentFolder(filePath: string): string {
  const norm = filePath.replace(/\\/g, "/");
  const idx = norm.lastIndexOf("/");
  return idx > 0 ? filePath.slice(0, idx) : filePath;
}

function OptimizedImage({ item, alt, className }: { item: api.MediaItem; alt: string; className?: string }) {
  const direct = item.thumbnailPath ? api.mediaUrl(item.thumbnailPath) : api.mediaUrl(item.path);
  const [src, setSrc] = useState(direct);

  useEffect(() => {
    let alive = true;
    setSrc(direct);
    if (!item.thumbnailPath && item.kind === "image") {
      void getCachedThumbnail(`${item.id}:${item.modified}`, api.mediaUrl(item.path)).then((thumb) => {
        if (alive) setSrc(thumb);
      });
    }
    return () => {
      alive = false;
    };
  }, [direct, item.id, item.modified, item.path, item.thumbnailPath, item.kind]);

  return <img src={src} alt={alt} loading="lazy" className={className} />;
}

function GameAlbumCard({
  group,
  onSelect,
}: {
  group: api.GameMediaGroup;
  onSelect: () => void;
}) {
  const { t } = useI18n();
  const { coverUrl } = useSteamCoverUrls(group.gameName, group.steamAppId, group.engine);
  const previewSrc = group.previewImage ? api.mediaUrl(group.previewImage) : coverUrl;
  const firstVideo = useMemo(() => group.items.find((i) => i.kind === "video"), [group.items]);
  const sources = useMemo(() => Array.from(new Set(group.items.map((i) => i.source))), [group.items]);

  return (
    <button
      type="button"
      onClick={onSelect}
      className="group relative flex flex-col overflow-hidden rounded-2xl border border-ink/10 bg-surface/80 text-left backdrop-blur-xl transition-all duration-300 hover:-translate-y-1 hover:border-accent/40 hover:shadow-[0_18px_40px_-14px_rgba(0,0,0,0.45)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent cursor-pointer"
    >
      <div className="relative aspect-video w-full overflow-hidden bg-well">
        {previewSrc ? (
          <img
            src={previewSrc}
            alt={group.gameName}
            loading="lazy"
            className="h-full w-full object-cover transition-transform duration-500 group-hover:scale-[1.04]"
          />
        ) : firstVideo ? (
          <div className="relative flex h-full w-full items-center justify-center bg-gradient-to-br from-accent/20 via-well to-surface">
            <video src={api.mediaUrl(firstVideo.path)} preload="metadata" muted className="h-full w-full object-cover opacity-80" />
            <div className="absolute inset-0 flex items-center justify-center bg-black/25">
              <div className="flex h-12 w-12 items-center justify-center rounded-full border border-white/25 bg-black/55 text-white backdrop-blur-md">
                <Play size={20} className="translate-x-0.5 fill-white" />
              </div>
            </div>
          </div>
        ) : (
          <div className="flex h-full w-full items-center justify-center bg-gradient-to-br from-accent/15 via-well to-surface">
            <Camera size={32} className="text-fg-faint" />
          </div>
        )}

        <div className="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/80 via-black/15 to-transparent" />

        <div className="absolute left-3 top-3 flex flex-wrap gap-1.5">
          {sources.map((src) => (
            <span
              key={src}
              className="rounded-full border border-white/20 bg-black/55 px-2.5 py-0.5 text-[10px] font-semibold uppercase tracking-wider text-white backdrop-blur-md"
            >
              {sourceBadgeLabel(src)}
            </span>
          ))}
        </div>

        <div className="absolute right-3 top-3 flex items-center gap-1.5">
          {group.photoCount > 0 && (
            <span className="inline-flex items-center gap-1 rounded-full border border-white/20 bg-black/55 px-2.5 py-0.5 text-[11px] font-medium text-white backdrop-blur-md">
              <ImageIcon size={11} />
              {group.photoCount}
            </span>
          )}
          {group.videoCount > 0 && (
            <span className="inline-flex items-center gap-1 rounded-full border border-white/25 bg-accent/80 px-2.5 py-0.5 text-[11px] font-semibold text-white backdrop-blur-md">
              <Film size={11} />
              {group.videoCount}
            </span>
          )}
        </div>

        <div className="absolute inset-x-0 bottom-0 p-3.5 text-white">
          <h3 className="truncate text-base font-semibold tracking-tight drop-shadow-sm">{group.gameName}</h3>
          <p className="mt-0.5 text-xs text-white/80">
            {t("media.albumMeta", {
              photos: group.photoCount,
              videos: group.videoCount,
              size: formatBytes(group.totalSizeBytes),
            })}
          </p>
        </div>
      </div>

      <div className="flex items-center justify-between gap-2 px-3.5 py-2.5 text-xs text-fg-muted">
        <span className="truncate">
          {group.latestModified ? timeAgo(group.latestModified) : t("common.unknownDate")}
        </span>
        <span className="font-medium text-accent transition-transform group-hover:translate-x-0.5">
          {t("media.openAlbum")} →
        </span>
      </div>
    </button>
  );
}

function MediaTile({
  item,
  isFavorite,
  onToggleFavorite,
  albums,
  onToggleAlbum,
  onOpen,
}: {
  item: api.MediaItem;
  isFavorite: boolean;
  onToggleFavorite: () => void;
  albums: MediaAlbum[];
  onToggleAlbum: (albumId: string) => void;
  onOpen: () => void;
}) {
  const { t } = useI18n();
  const [videoThumbError, setVideoThumbError] = useState(false);
  const [albumMenuOpen, setAlbumMenuOpen] = useState(false);

  return (
    <div className="group relative flex flex-col overflow-hidden rounded-2xl border border-ink/10 bg-surface/80 text-left backdrop-blur-md transition-all duration-300 hover:-translate-y-0.5 hover:border-accent/40 hover:shadow-lg">
      <button
        type="button"
        onClick={onOpen}
        className="relative aspect-video w-full overflow-hidden bg-well cursor-pointer focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent"
      >
        {item.kind === "image" ? (
          <OptimizedImage
            item={item}
            alt={item.fileName}
            className="h-full w-full object-cover transition-transform duration-500 group-hover:scale-[1.04]"
          />
        ) : !videoThumbError ? (
          <>
            <video
              src={api.mediaUrl(item.path)}
              preload="metadata"
              muted
              playsInline
              onError={() => setVideoThumbError(true)}
              className="h-full w-full object-cover transition-transform duration-500 group-hover:scale-[1.03]"
            />
            <div className="absolute inset-0 flex items-center justify-center bg-black/25 transition-colors group-hover:bg-black/35">
              <div className="flex h-12 w-12 items-center justify-center rounded-full border border-white/30 bg-black/60 text-white shadow-lg backdrop-blur-md transition-transform duration-300 group-hover:scale-110">
                <Play size={20} className="translate-x-0.5 fill-white" />
              </div>
            </div>
          </>
        ) : (
          <div className="flex h-full w-full flex-col items-center justify-center gap-2 bg-gradient-to-br from-accent/20 via-well to-surface text-fg-muted">
            <Film size={28} className="text-accent" />
            <span className="text-[11px] font-medium uppercase tracking-wider">{item.ext}</span>
          </div>
        )}

        <div className="absolute left-2.5 top-2.5 flex items-center gap-1.5">
          <span
            className={cn(
              "inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wider backdrop-blur-md",
              item.kind === "video"
                ? "border-white/25 bg-accent/85 text-white"
                : "border-white/20 bg-black/55 text-white",
            )}
          >
            {item.kind === "video" ? <Video size={10} /> : <ImageIcon size={10} />}
            {item.ext}
          </span>
        </div>

        <span className="absolute right-2.5 top-2.5 rounded-full border border-white/20 bg-black/55 px-2 py-0.5 text-[10px] font-medium text-white backdrop-blur-md">
          {sourceBadgeLabel(item.source)}
        </span>
      </button>

      <div className="flex items-center justify-between gap-2 px-3 py-2">
        <div className="min-w-0 flex-1">
          <p className="truncate text-xs font-medium text-fg" title={item.fileName}>{item.fileName}</p>
          <p className="truncate text-[10px] text-fg-muted">
            {item.gameName} · {formatBytes(item.sizeBytes)}
          </p>
        </div>

        <div className="relative flex items-center gap-1 shrink-0">
          <button
            type="button"
            onClick={onToggleFavorite}
            className="rounded-lg p-1.5 text-fg-muted transition-colors hover:bg-ink/10 hover:text-amber-400 cursor-pointer"
            title={isFavorite ? t("media.unfavorite") : t("media.favorite")}
            aria-label={isFavorite ? t("media.unfavorite") : t("media.favorite")}
          >
            <Star size={14} className={isFavorite ? "fill-amber-400 text-amber-400" : ""} />
          </button>

          {albums.length > 0 && (
            <button
              type="button"
              onClick={() => setAlbumMenuOpen((v) => !v)}
              className="rounded-lg p-1.5 text-fg-muted transition-colors hover:bg-ink/10 hover:text-accent cursor-pointer"
              title={t("media.addToAlbum")}
              aria-label={t("media.addToAlbum")}
            >
              <FolderHeart size={14} />
            </button>
          )}

          {albumMenuOpen && albums.length > 0 && (
            <div className="absolute bottom-9 right-0 z-30 w-44 rounded-xl border border-ink/15 bg-surface/95 p-1.5 shadow-xl backdrop-blur-xl">
              <p className="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider text-fg-faint">
                {t("media.addToAlbum")}
              </p>
              {albums.map((alb) => {
                const inside = alb.itemIds.includes(item.id);
                return (
                  <button
                    key={alb.id}
                    type="button"
                    onClick={() => {
                      onToggleAlbum(alb.id);
                      setAlbumMenuOpen(false);
                    }}
                    className="flex w-full items-center justify-between rounded-lg px-2 py-1.5 text-left text-xs text-fg hover:bg-accent/15 cursor-pointer"
                  >
                    <span className="truncate">{alb.name}</span>
                    {inside && <Check size={12} className="shrink-0 text-accent" />}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

export default function MediaVault() {
  const {
    games,
    settings,
    updateSettings,
    toggleFavoriteMedia,
    createMediaAlbum,
    renameMediaAlbum,
    deleteMediaAlbum,
    toggleMediaInAlbum,
  } = useApp();
  const { t } = useI18n();

  const [library, setLibrary] = useState<api.MediaLibrary | null>(null);
  const [loading, setLoading] = useState(true);
  const [viewMode, setViewMode] = useState<ViewMode>("games");
  const [search, setSearch] = useState("");
  const [sourceFilter, setSourceFilter] = useState<"all" | api.MediaSource>("all");
  const [sortBy, setSortBy] = useState<MediaSort>("recent");
  const [selectedGroupKey, setSelectedGroupKey] = useState<string | null>(null);
  const [selectedAlbumId, setSelectedAlbumId] = useState<string | null>(null);
  const [itemTypeFilter, setItemTypeFilter] = useState<TypeFilter>("all");
  const [viewerIndex, setViewerIndex] = useState<number | null>(null);
  const [videoPlaybackError, setVideoPlaybackError] = useState(false);

  const [newAlbumOpen, setNewAlbumOpen] = useState(false);
  const [newAlbumName, setNewAlbumName] = useState("");
  const [renamingAlbumId, setRenamingAlbumId] = useState<string | null>(null);
  const [renameText, setRenameText] = useState("");
  const [gameBackups, setGameBackups] = useState<api.BackupInfo[]>([]);

  const favSet = useMemo(() => new Set(settings.favoriteMediaIds ?? []), [settings.favoriteMediaIds]);
  const albums = settings.mediaAlbums ?? [];

  const loadMedia = useCallback(
    async (silent = false) => {
      if (!silent) setLoading(true);
      try {
        const includeAll = (settings.mediaScope ?? "gamesOnly") === "allMedia";
        const res = await api.scanMedia(games, settings.mediaDirs ?? [], includeAll);
        setLibrary(res);
      } catch (e) {
        if (!silent) toast.error(t("media.scanFailed"), { description: errMsg(e) });
      } finally {
        if (!silent) setLoading(false);
      }
    },
    [games, settings.mediaDirs, settings.mediaScope, t],
  );

  useEffect(() => {
    void loadMedia(false);
  }, [loadMedia]);

  // Import automatique : rafraîchissement silencieux au retour sur la fenêtre ou périodiquement
  useEffect(() => {
    const onFocus = () => void loadMedia(true);
    window.addEventListener("focus", onFocus);
    const id = setInterval(() => void loadMedia(true), 25_000);
    return () => {
      window.removeEventListener("focus", onFocus);
      clearInterval(id);
    };
  }, [loadMedia]);

  const allItems = useMemo(() => {
    const flat: api.MediaItem[] = [];
    for (const g of library?.groups ?? []) {
      flat.push(...g.items);
    }
    flat.sort((a, b) => b.modified - a.modified);
    return flat;
  }, [library]);

  const itemById = useMemo(() => {
    const m = new Map<string, api.MediaItem>();
    for (const it of allItems) m.set(it.id, it);
    return m;
  }, [allItems]);

  const addCustomFolder = async () => {
    const dir = await api.pickPath("folder");
    if (!dir) return;
    const current = settings.mediaDirs ?? [];
    if (current.includes(dir)) {
      toast.info(t("media.folderAlreadyAdded"));
      return;
    }
    updateSettings({ mediaDirs: [...current, dir] });
    toast.success(t("media.folderAdded"));
  };

  const removeCustomFolder = (dir: string) => {
    updateSettings({ mediaDirs: (settings.mediaDirs ?? []).filter((d) => d !== dir) });
  };

  const handleCreateAlbum = (e: React.FormEvent) => {
    e.preventDefault();
    if (!newAlbumName.trim()) return;
    createMediaAlbum(newAlbumName.trim());
    toast.success(t("media.albumCreated"));
    setNewAlbumName("");
    setNewAlbumOpen(false);
  };

  const filteredGroups = useMemo(() => {
    const groups = library?.groups ?? [];
    const q = search.trim().toLowerCase();
    const list = groups.filter((g) => {
      if (q) {
        const matchGame = g.gameName.toLowerCase().includes(q);
        const matchFile = g.items.some((i) => i.fileName.toLowerCase().includes(q));
        if (!matchGame && !matchFile) return false;
      }
      if (sourceFilter !== "all" && !g.items.some((i) => i.source === sourceFilter)) return false;
      return true;
    });
    const sorted = [...list];
    sorted.sort((a, b) => {
      if (sortBy === "name") return a.gameName.localeCompare(b.gameName);
      if (sortBy === "count") return b.items.length - a.items.length;
      if (sortBy === "size") return b.totalSizeBytes - a.totalSizeBytes;
      return b.latestModified - a.latestModified;
    });
    return sorted;
  }, [library, search, sourceFilter, sortBy]);

  const selectedGroup = useMemo(
    () => (library?.groups ?? []).find((g) => g.key === selectedGroupKey) ?? null,
    [library, selectedGroupKey],
  );

  const selectedAlbum = useMemo(
    () => albums.find((a) => a.id === selectedAlbumId) ?? null,
    [albums, selectedAlbumId],
  );

  const visibleItems = useMemo(() => {
    let base: api.MediaItem[] = [];
    if (selectedGroup) {
      base = selectedGroup.items;
    } else if (selectedAlbum) {
      base = selectedAlbum.itemIds.map((id) => itemById.get(id)).filter((x): x is api.MediaItem => !!x);
    } else if (viewMode === "favorites") {
      base = allItems.filter((it) => favSet.has(it.id));
    } else if (viewMode === "all") {
      base = allItems;
    } else {
      return [];
    }

    const q = search.trim().toLowerCase();
    return base.filter((item) => {
      if (itemTypeFilter !== "all" && item.kind !== itemTypeFilter) return false;
      if (sourceFilter !== "all" && item.source !== sourceFilter) return false;
      if (q && !item.fileName.toLowerCase().includes(q) && !item.gameName.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [selectedGroup, selectedAlbum, viewMode, allItems, favSet, itemById, itemTypeFilter, sourceFilter, search]);

  const activeItem =
    viewerIndex !== null && viewerIndex >= 0 && viewerIndex < visibleItems.length
      ? visibleItems[viewerIndex]
      : null;

  useEffect(() => {
    setVideoPlaybackError(false);
    if (!activeItem?.gameId) {
      setGameBackups([]);
      return;
    }
    api.listBackups(activeItem.gameId).then(setGameBackups).catch(() => setGameBackups([]));
  }, [activeItem?.path, activeItem?.gameId]);

  const closestBackup = useMemo(() => {
    if (!activeItem || gameBackups.length === 0) return null;
    let best = gameBackups[0];
    let bestDiff = Math.abs(best.createdAt - activeItem.modified);
    for (const b of gameBackups) {
      const d = Math.abs(b.createdAt - activeItem.modified);
      if (d < bestDiff) {
        best = b;
        bestDiff = d;
      }
    }
    return best;
  }, [activeItem, gameBackups]);

  useEffect(() => {
    if (viewerIndex === null) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setViewerIndex(null);
      } else if (e.key === "ArrowLeft") {
        setViewerIndex((i) => (i === null ? null : (i - 1 + visibleItems.length) % visibleItems.length));
      } else if (e.key === "ArrowRight") {
        setViewerIndex((i) => (i === null ? null : (i + 1) % visibleItems.length));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [viewerIndex, visibleItems.length]);

  const openExternal = async (path: string) => {
    try {
      await api.openMediaExternal(path);
    } catch (e) {
      toast.error(t("common.error"), { description: errMsg(e) });
    }
  };

  const openFolder = async (path: string) => {
    try {
      await api.openSaveFolder(parentFolder(path));
    } catch (e) {
      toast.error(t("common.error"), { description: errMsg(e) });
    }
  };

  const copyPath = async (path: string) => {
    try {
      await navigator.clipboard.writeText(path);
      toast.success(t("game.copied"));
    } catch {
      toast.error(t("common.error"));
    }
  };

  const inDetail = !!selectedGroup || !!selectedAlbum;

  return (
    <div className="flex h-full flex-col overflow-y-auto pr-1 space-y-5">
      {/* En-tête */}
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div>
          {selectedGroup ? (
            <div className="flex flex-wrap items-center gap-3">
              <Button
                variant="glass"
                size="sm"
                onClick={() => {
                  setSelectedGroupKey(null);
                  setItemTypeFilter("all");
                  setViewerIndex(null);
                }}
              >
                <ArrowLeft size={15} /> {t("media.backToGames")}
              </Button>
              <div>
                <h1 className="font-display text-2xl font-bold tracking-tight text-fg">{selectedGroup.gameName}</h1>
                <p className="text-sm text-fg-muted">
                  {t("media.albumMeta", {
                    photos: selectedGroup.photoCount,
                    videos: selectedGroup.videoCount,
                    size: formatBytes(selectedGroup.totalSizeBytes),
                  })}
                </p>
              </div>
            </div>
          ) : selectedAlbum ? (
            <div className="flex flex-wrap items-center gap-3">
              <Button
                variant="glass"
                size="sm"
                onClick={() => {
                  setSelectedAlbumId(null);
                  setItemTypeFilter("all");
                  setViewerIndex(null);
                }}
              >
                <ArrowLeft size={15} /> {t("media.tabAlbums")}
              </Button>
              <div>
                <h1 className="font-display text-2xl font-bold tracking-tight text-fg">{selectedAlbum.name}</h1>
                <p className="text-sm text-fg-muted">
                  {visibleItems.length} {t("media.itemsLabel")}
                </p>
              </div>
            </div>
          ) : (
            <>
              <div className="flex flex-wrap items-center gap-2.5">
                <h1 className="font-display text-2xl font-bold tracking-tight text-fg">{t("media.title")}</h1>
                <span className="inline-flex items-center gap-1 rounded-full border border-accent/30 bg-accent/15 px-2.5 py-0.5 text-xs font-medium text-accent">
                  <Sparkles size={12} /> {t("media.inPlaceBadge")}
                </span>
                <button
                  type="button"
                  onClick={() =>
                    updateSettings({
                      mediaScope: (settings.mediaScope ?? "gamesOnly") === "allMedia" ? "gamesOnly" : "allMedia",
                    })
                  }
                  className="rounded-full border border-ink/15 bg-well px-2.5 py-0.5 text-xs font-medium text-fg-soft hover:border-accent/40 hover:text-fg transition-colors cursor-pointer"
                  title={t("settings.mediaDesc")}
                >
                  {(settings.mediaScope ?? "gamesOnly") === "allMedia"
                    ? t("media.scopeAllPill")
                    : t("media.scopeGamesPill")}
                </button>
              </div>
              <p className="mt-1 text-sm text-fg-muted">
                {t("media.subtitle", {
                  games: library?.groups.length ?? 0,
                  photos: library?.totalPhotos ?? 0,
                  videos: library?.totalVideos ?? 0,
                  size: formatBytes(library?.totalSizeBytes ?? 0),
                })}
                {(library?.duplicatesSkipped ?? 0) > 0 && (
                  <span className="ml-2 text-xs text-accent-soft">
                    · {t("media.duplicatesSkipped", { count: library?.duplicatesSkipped ?? 0 })}
                  </span>
                )}
              </p>
            </>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {selectedGroup && visibleItems[0] && (
            <Button variant="glass" size="sm" onClick={() => void openFolder(visibleItems[0].path)}>
              <FolderOpen size={15} /> {t("media.openFolder")}
            </Button>
          )}
          <Button variant="glass" size="sm" onClick={() => setNewAlbumOpen(true)}>
            <Plus size={15} className="text-accent-soft" /> {t("media.newAlbumBtn")}
          </Button>
          <Button variant="glass" size="sm" onClick={() => void addCustomFolder()}>
            <FolderPlus size={15} /> {t("media.addFolder")}
          </Button>
          <Button variant="primary" size="sm" onClick={() => void loadMedia(false)} disabled={loading}>
            <RefreshCw size={15} className={cn(loading && "animate-spin")} />
            {t("common.refresh")}
          </Button>
        </div>
      </div>

      {/* Formulaire de création d'album */}
      {newAlbumOpen && (
        <form
          onSubmit={handleCreateAlbum}
          className="flex flex-wrap items-center gap-2 rounded-2xl border border-accent/35 bg-accent/10 p-3 backdrop-blur-md"
        >
          <FolderHeart size={16} className="text-accent-soft shrink-0" />
          <input
            className="field-input h-9 flex-1 min-w-[200px] text-xs"
            placeholder={t("media.albumNamePh")}
            value={newAlbumName}
            onChange={(e) => setNewAlbumName(e.target.value)}
            autoFocus
          />
          <Button variant="primary" size="sm" type="submit" disabled={!newAlbumName.trim()}>
            {t("common.confirm")}
          </Button>
          <Button variant="ghost" size="sm" type="button" onClick={() => setNewAlbumOpen(false)}>
            {t("common.cancel")}
          </Button>
        </form>
      )}

      {/* Onglets principaux (hors vue détaillée d'un jeu/album) */}
      {!inDetail && (
        <div className="flex flex-wrap items-center gap-2">
          {(
            [
              { id: "games" as const, icon: Gamepad2, label: `${t("media.tabGames")} (${library?.groups.length ?? 0})` },
              { id: "albums" as const, icon: FolderHeart, label: `${t("media.tabAlbums")} (${albums.length})` },
              { id: "favorites" as const, icon: Star, label: `${t("media.tabFavorites")} (${allItems.filter((i) => favSet.has(i.id)).length})` },
              { id: "all" as const, icon: Layers, label: `${t("media.tabAllMedia")} (${allItems.length})` },
            ]
          ).map(({ id, icon: Icon, label }) => (
            <button
              key={id}
              type="button"
              onClick={() => {
                setViewMode(id);
                setViewerIndex(null);
              }}
              className={cn(
                "inline-flex items-center gap-2 rounded-xl border px-3.5 py-2 text-xs font-medium transition-all cursor-pointer",
                viewMode === id
                  ? "border-accent/50 bg-accent/20 text-fg shadow-xs"
                  : "border-ink/10 bg-well/60 text-fg-muted hover:text-fg",
              )}
            >
              <Icon size={14} className={viewMode === id ? "text-accent-soft" : ""} />
              <span>{label}</span>
            </button>
          ))}
        </div>
      )}

      {/* Dossiers personnalisés éventuels */}
      {(settings.mediaDirs?.length ?? 0) > 0 && !inDetail && (
        <div className="flex flex-wrap items-center gap-2 rounded-2xl border border-ink/10 bg-surface/60 px-3.5 py-2.5 text-xs backdrop-blur-md">
          <span className="font-medium text-fg-muted">{t("media.customFolders")} :</span>
          {(settings.mediaDirs ?? []).map((dir) => (
            <span key={dir} className="inline-flex items-center gap-1.5 rounded-lg border border-ink/10 bg-well px-2.5 py-1 text-fg">
              <span className="max-w-[260px] truncate">{dir}</span>
              <button type="button" onClick={() => removeCustomFolder(dir)} className="text-fg-muted hover:text-rose-500" aria-label={t("common.delete")}>
                <X size={12} />
              </button>
            </span>
          ))}
        </div>
      )}

      {/* Barre de filtres */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-ink/10 bg-surface/70 p-3 backdrop-blur-xl">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative w-64 max-w-full">
            <Search size={15} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-fg-muted" />
            <input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder={inDetail || viewMode !== "games" ? t("media.searchFile") : t("media.searchGame")}
              className="field-input h-9 w-full pl-9 text-xs"
            />
          </div>

          {(inDetail || viewMode === "favorites" || viewMode === "all") && (
            <div className="flex items-center gap-1.5">
              {(["all", "image", "video"] as TypeFilter[]).map((kind) => (
                <button
                  key={kind}
                  type="button"
                  onClick={() => {
                    setItemTypeFilter(kind);
                    setViewerIndex(null);
                  }}
                  className={cn(
                    "inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 text-xs font-medium transition-all cursor-pointer",
                    itemTypeFilter === kind
                      ? "border-accent/45 bg-accent/15 text-accent"
                      : "border-ink/10 bg-well/60 text-fg-muted hover:text-fg",
                  )}
                >
                  {kind === "image" && <ImageIcon size={13} />}
                  {kind === "video" && <Video size={13} />}
                  {kind === "all" && t("media.filterAll")}
                  {kind === "image" && t("media.photos")}
                  {kind === "video" && t("media.videos")}
                </button>
              ))}
            </div>
          )}

          <div className="flex flex-wrap items-center gap-1.5">
            {(["all", "steam", "nvidia", "xbox", "custom"] as const).map((src) => (
              <button
                key={src}
                type="button"
                onClick={() => setSourceFilter(src)}
                className={cn(
                  "rounded-xl border px-2.5 py-1.5 text-xs font-medium transition-all cursor-pointer",
                  sourceFilter === src
                    ? "border-accent/45 bg-accent/15 text-accent"
                    : "border-ink/10 bg-well/50 text-fg-muted hover:text-fg",
                )}
              >
                {src === "all" ? t("media.allSources") : sourceBadgeLabel(src)}
              </button>
            ))}
          </div>
        </div>

        {!inDetail && viewMode === "games" && (
          <div className="flex items-center gap-2 text-xs">
            <span className="text-fg-muted">{t("games.sortLabel")}</span>
            <select value={sortBy} onChange={(e) => setSortBy(e.target.value as MediaSort)} className="field-input h-8 py-0 text-xs">
              <option value="recent">{t("games.sortRecent")}</option>
              <option value="name">{t("games.sortNameAsc")}</option>
              <option value="count">{t("games.sortFiles")}</option>
              <option value="size">{t("games.sortSize")}</option>
            </select>
          </div>
        )}
      </div>

      {/* Contenu */}
      {loading ? (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
          {Array.from({ length: 8 }).map((_, i) => (
            <div key={i} className="aspect-video animate-pulse rounded-2xl border border-ink/10 bg-well" />
          ))}
        </div>
      ) : inDetail || viewMode === "favorites" || viewMode === "all" ? (
        visibleItems.length === 0 ? (
          <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-dashed border-ink/15 bg-surface/50 py-16 text-center">
            {viewMode === "favorites" ? <Star size={36} className="text-fg-faint" /> : <Camera size={36} className="text-fg-faint" />}
            <p className="text-sm font-medium text-fg">
              {viewMode === "favorites" ? t("media.emptyFavorites") : t("media.emptyFiltered")}
            </p>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-4 pb-6 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
            {visibleItems.map((item, idx) => (
              <MediaTile
                key={item.id}
                item={item}
                isFavorite={favSet.has(item.id)}
                onToggleFavorite={() => toggleFavoriteMedia(item.id)}
                albums={albums}
                onToggleAlbum={(albId) => toggleMediaInAlbum(albId, item.id)}
                onOpen={() => setViewerIndex(idx)}
              />
            ))}
          </div>
        )
      ) : viewMode === "albums" ? (
        albums.length === 0 ? (
          <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-dashed border-ink/15 bg-surface/50 px-6 py-16 text-center">
            <FolderHeart size={40} className="text-fg-faint" />
            <div className="max-w-md space-y-1">
              <p className="text-base font-semibold text-fg">{t("media.emptyAlbumsTitle")}</p>
              <p className="text-sm text-fg-muted">{t("media.emptyAlbumsDesc")}</p>
            </div>
            <Button variant="primary" size="sm" onClick={() => setNewAlbumOpen(true)}>
              <Plus size={15} /> {t("media.newAlbumBtn")}
            </Button>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-4 pb-6 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
            {albums.map((alb) => {
              const albItems = alb.itemIds.map((id) => itemById.get(id)).filter((x): x is api.MediaItem => !!x);
              const coverItem = albItems.find((i) => i.kind === "image");
              return (
                <div
                  key={alb.id}
                  className="group flex flex-col overflow-hidden rounded-2xl border border-ink/10 bg-surface/80 backdrop-blur-xl transition-all hover:border-accent/40"
                >
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedAlbumId(alb.id);
                      setItemTypeFilter("all");
                      setViewerIndex(null);
                    }}
                    className="relative aspect-video w-full overflow-hidden bg-well text-left cursor-pointer"
                  >
                    {coverItem ? (
                      <OptimizedImage
                        item={coverItem}
                        alt={alb.name}
                        className="h-full w-full object-cover transition-transform duration-500 group-hover:scale-[1.04]"
                      />
                    ) : (
                      <div className="flex h-full w-full items-center justify-center bg-gradient-to-br from-accent/15 via-well to-surface">
                        <FolderHeart size={32} className="text-fg-faint" />
                      </div>
                    )}
                    <div className="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/80 via-transparent to-transparent" />
                    <div className="absolute inset-x-0 bottom-0 p-3 text-white">
                      <p className="truncate font-semibold">{alb.name}</p>
                      <p className="text-xs text-white/75">{albItems.length} {t("media.itemsLabel")}</p>
                    </div>
                  </button>
                  <div className="flex items-center justify-between gap-2 px-3 py-2 text-xs">
                    {renamingAlbumId === alb.id ? (
                      <form
                        onSubmit={(e) => {
                          e.preventDefault();
                          renameMediaAlbum(alb.id, renameText);
                          setRenamingAlbumId(null);
                        }}
                        className="flex flex-1 items-center gap-1"
                      >
                        <input
                          className="field-input h-7 flex-1 text-xs"
                          value={renameText}
                          onChange={(e) => setRenameText(e.target.value)}
                          autoFocus
                        />
                        <Button variant="primary" size="sm" type="submit" className="h-7 px-2 text-xs">
                          OK
                        </Button>
                      </form>
                    ) : (
                      <>
                        <span className="truncate text-fg-muted">{alb.name}</span>
                        <div className="flex items-center gap-1">
                          <button
                            type="button"
                            onClick={() => {
                              setRenamingAlbumId(alb.id);
                              setRenameText(alb.name);
                            }}
                            className="rounded p-1 text-fg-muted hover:text-fg"
                            title={t("media.renameAlbum")}
                          >
                            <Pencil size={13} />
                          </button>
                          <button
                            type="button"
                            onClick={() => deleteMediaAlbum(alb.id)}
                            className="rounded p-1 text-fg-muted hover:text-rose-500"
                            title={t("common.delete")}
                          >
                            <Trash2 size={13} />
                          </button>
                        </div>
                      </>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )
      ) : filteredGroups.length === 0 ? (
        <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-dashed border-ink/15 bg-surface/50 px-6 py-16 text-center">
          <Camera size={40} className="text-fg-faint" />
          <div className="max-w-md space-y-1">
            <p className="text-base font-semibold text-fg">{t("media.emptyTitle")}</p>
            <p className="text-sm text-fg-muted">{t("media.emptyDesc")}</p>
          </div>
          <Button variant="primary" size="sm" onClick={() => void addCustomFolder()}>
            <FolderPlus size={15} /> {t("media.addFolder")}
          </Button>
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-4 pb-6 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
          {filteredGroups.map((group) => (
            <GameAlbumCard
              key={group.key}
              group={group}
              onSelect={() => {
                setSelectedGroupKey(group.key);
                setItemTypeFilter("all");
                setViewerIndex(null);
              }}
            />
          ))}
        </div>
      )}

      {/* Visionneuse plein écran Image & Vidéo */}
      {activeItem && viewerIndex !== null && (
        <div className="fixed inset-0 z-50 flex flex-col bg-black/92 text-white backdrop-blur-xl" onClick={() => setViewerIndex(null)}>
          {/* Top bar */}
          <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/10 px-5 py-3" onClick={(e) => e.stopPropagation()}>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <span className="rounded-md bg-white/10 px-2 py-0.5 text-[11px] font-semibold uppercase">
                  {sourceBadgeLabel(activeItem.source)}
                </span>
                <p className="truncate text-sm font-semibold">{activeItem.fileName}</p>
                <span className="text-xs text-white/60">
                  ({viewerIndex + 1} / {visibleItems.length})
                </span>
                {closestBackup && (
                  <span className="inline-flex items-center gap-1 rounded-md border border-white/20 bg-white/10 px-2 py-0.5 text-[11px] text-white/90">
                    <Archive size={11} />
                    {t("media.closestBackup", { date: formatDateTime(closestBackup.createdAt) })}
                  </span>
                )}
              </div>
              <p className="mt-0.5 truncate text-xs text-white/60">
                {activeItem.gameName} · {formatBytes(activeItem.sizeBytes)} ·{" "}
                {activeItem.modified ? formatDateTime(activeItem.modified) : ""}
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <Button variant="glass" size="sm" onClick={() => toggleFavoriteMedia(activeItem.id)}>
                <Star size={14} className={favSet.has(activeItem.id) ? "fill-amber-400 text-amber-400" : ""} />
                {favSet.has(activeItem.id) ? t("media.unfavorite") : t("media.favorite")}
              </Button>
              {albums.length > 0 && (
                <select
                  className="field-input h-8 max-w-[160px] bg-white/10 text-xs text-white"
                  value=""
                  onChange={(e) => {
                    if (e.target.value) toggleMediaInAlbum(e.target.value, activeItem.id);
                  }}
                >
                  <option value="">+ {t("media.addToAlbum")}</option>
                  {albums.map((a) => (
                    <option key={a.id} value={a.id} className="text-black">
                      {a.itemIds.includes(activeItem.id) ? `✓ ${a.name}` : a.name}
                    </option>
                  ))}
                </select>
              )}
              <Button variant="glass" size="sm" onClick={() => void openExternal(activeItem.path)}>
                <ExternalLink size={14} /> {t("media.openExternal")}
              </Button>
              <Button variant="glass" size="sm" onClick={() => void openFolder(activeItem.path)}>
                <FolderOpen size={14} /> {t("media.openFolder")}
              </Button>
              <Button variant="glass" size="sm" onClick={() => void copyPath(activeItem.path)}>
                <Copy size={14} /> {t("game.copyPath")}
              </Button>
              <button
                type="button"
                onClick={() => setViewerIndex(null)}
                className="flex h-9 w-9 items-center justify-center rounded-xl border border-white/15 bg-white/10 text-white hover:bg-white/20"
                aria-label={t("common.close")}
              >
                <X size={18} />
              </button>
            </div>
          </div>

          {/* Zone centrale média (haute qualité originale) */}
          <div className="relative flex flex-1 items-center justify-center overflow-hidden p-4 sm:p-8" onClick={(e) => e.stopPropagation()}>
            {visibleItems.length > 1 && (
              <button
                type="button"
                onClick={() => setViewerIndex((viewerIndex - 1 + visibleItems.length) % visibleItems.length)}
                className="absolute left-4 z-10 flex h-11 w-11 items-center justify-center rounded-full border border-white/20 bg-black/60 text-white backdrop-blur-md transition hover:bg-white/20"
                aria-label="Previous"
              >
                <ChevronLeft size={22} />
              </button>
            )}

            {activeItem.kind === "image" ? (
              <img
                key={activeItem.path}
                src={api.mediaUrl(activeItem.path)}
                alt={activeItem.fileName}
                className="max-h-[74vh] max-w-full rounded-xl object-contain shadow-2xl"
              />
            ) : !videoPlaybackError ? (
              <video
                key={activeItem.path}
                src={api.mediaUrl(activeItem.path)}
                controls
                autoPlay
                playsInline
                onError={() => setVideoPlaybackError(true)}
                className="max-h-[74vh] max-w-full rounded-xl bg-black shadow-2xl"
              />
            ) : (
              <div className="flex max-w-md flex-col items-center gap-3 rounded-2xl border border-white/15 bg-white/10 p-6 text-center backdrop-blur-md">
                <Film size={36} className="text-accent" />
                <p className="text-sm font-medium">{t("media.videoCodecFallback", { ext: activeItem.ext.toUpperCase() })}</p>
                <Button variant="primary" size="sm" onClick={() => void openExternal(activeItem.path)}>
                  <ExternalLink size={14} /> {t("media.openExternal")}
                </Button>
              </div>
            )}

            {visibleItems.length > 1 && (
              <button
                type="button"
                onClick={() => setViewerIndex((viewerIndex + 1) % visibleItems.length)}
                className="absolute right-4 z-10 flex h-11 w-11 items-center justify-center rounded-full border border-white/20 bg-black/60 text-white backdrop-blur-md transition hover:bg-white/20"
                aria-label="Next"
              >
                <ChevronRight size={22} />
              </button>
            )}
          </div>

          {/* Pellicule miniature */}
          {visibleItems.length > 1 && (
            <div className="flex gap-2 overflow-x-auto border-t border-white/10 px-5 py-3" onClick={(e) => e.stopPropagation()}>
              {visibleItems.map((it, idx) => (
                <button
                  key={it.id}
                  type="button"
                  onClick={() => setViewerIndex(idx)}
                  className={cn(
                    "relative h-14 w-24 shrink-0 overflow-hidden rounded-lg border-2 transition-all",
                    idx === viewerIndex ? "border-accent scale-105" : "border-white/10 opacity-60 hover:opacity-100",
                  )}
                >
                  {it.kind === "image" ? (
                    <OptimizedImage item={it} alt={it.fileName} className="h-full w-full object-cover" />
                  ) : (
                    <div className="flex h-full w-full items-center justify-center bg-white/10">
                      <Play size={16} className="fill-white text-white" />
                    </div>
                  )}
                </button>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
