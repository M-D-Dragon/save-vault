import { useCallback, useEffect, useMemo, useState } from "react";
import {
  ArrowLeft,
  Camera,
  ChevronLeft,
  ChevronRight,
  Copy,
  ExternalLink,
  Film,
  FolderOpen,
  FolderPlus,
  Image as ImageIcon,
  Play,
  RefreshCw,
  Search,
  Sparkles,
  Video,
  X,
} from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { formatBytes, formatDateTime, timeAgo, useI18n } from "@/lib/i18n";
import { useApp } from "@/lib/store";
import { useSteamCoverUrls } from "@/lib/steam";
import { cn, errMsg } from "@/lib/utils";
import { Button } from "@/components/ui/button";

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
  const sources = useMemo(
    () => Array.from(new Set(group.items.map((i) => i.source))),
    [group.items],
  );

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
            <video
              src={api.mediaUrl(firstVideo.path)}
              preload="metadata"
              muted
              className="h-full w-full object-cover opacity-80"
            />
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
          <h3 className="truncate text-base font-semibold tracking-tight drop-shadow-sm">
            {group.gameName}
          </h3>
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
  onOpen,
}: {
  item: api.MediaItem;
  onOpen: () => void;
}) {
  const [videoThumbError, setVideoThumbError] = useState(false);

  return (
    <button
      type="button"
      onClick={onOpen}
      className="group relative flex flex-col overflow-hidden rounded-2xl border border-ink/10 bg-surface/80 text-left backdrop-blur-md transition-all duration-300 hover:-translate-y-0.5 hover:border-accent/40 hover:shadow-lg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent cursor-pointer"
    >
      <div className="relative aspect-video w-full overflow-hidden bg-well">
        {item.kind === "image" ? (
          <img
            src={api.mediaUrl(item.path)}
            alt={item.fileName}
            loading="lazy"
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
            <span className="text-[11px] font-medium uppercase tracking-wider">
              {item.ext}
            </span>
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
      </div>

      <div className="flex items-center justify-between gap-2 px-3 py-2">
        <span className="truncate text-xs font-medium text-fg">{item.fileName}</span>
        <span className="shrink-0 text-[11px] text-fg-muted">{formatBytes(item.sizeBytes)}</span>
      </div>
    </button>
  );
}

export default function MediaVault() {
  const { games, settings, updateSettings } = useApp();
  const { t } = useI18n();

  const [library, setLibrary] = useState<api.MediaLibrary | null>(null);
  const [loading, setLoading] = useState(true);
  const [search, setSearch] = useState("");
  const [sourceFilter, setSourceFilter] = useState<"all" | api.MediaSource>("all");
  const [sortBy, setSortBy] = useState<MediaSort>("recent");
  const [selectedGroupKey, setSelectedGroupKey] = useState<string | null>(null);
  const [itemTypeFilter, setItemTypeFilter] = useState<TypeFilter>("all");
  const [viewerIndex, setViewerIndex] = useState<number | null>(null);
  const [videoPlaybackError, setVideoPlaybackError] = useState(false);

  const loadMedia = useCallback(async () => {
    setLoading(true);
    try {
      const includeAll = (settings.mediaScope ?? "gamesOnly") === "allMedia";
      const res = await api.scanMedia(games, settings.mediaDirs ?? [], includeAll);
      setLibrary(res);
    } catch (e) {
      toast.error(t("media.scanFailed"), { description: errMsg(e) });
    } finally {
      setLoading(false);
    }
  }, [games, settings.mediaDirs, settings.mediaScope, t]);

  useEffect(() => {
    void loadMedia();
  }, [loadMedia]);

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

  const filteredGroups = useMemo(() => {
    const groups = library?.groups ?? [];
    const q = search.trim().toLowerCase();
    const list = groups.filter((g) => {
      if (q && !g.gameName.toLowerCase().includes(q)) return false;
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

  const visibleItems = useMemo(() => {
    if (!selectedGroup) return [];
    return selectedGroup.items.filter((item) => {
      if (itemTypeFilter !== "all" && item.kind !== itemTypeFilter) return false;
      if (sourceFilter !== "all" && item.source !== sourceFilter) return false;
      return true;
    });
  }, [selectedGroup, itemTypeFilter, sourceFilter]);

  const activeItem =
    viewerIndex !== null && viewerIndex >= 0 && viewerIndex < visibleItems.length
      ? visibleItems[viewerIndex]
      : null;

  useEffect(() => {
    setVideoPlaybackError(false);
  }, [activeItem?.path]);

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

  return (
    <div className="flex h-full flex-col overflow-y-auto pr-1 space-y-6">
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
                <h1 className="font-display text-2xl font-bold tracking-tight text-fg">
                  {selectedGroup.gameName}
                </h1>
                <p className="text-sm text-fg-muted">
                  {t("media.albumMeta", {
                    photos: selectedGroup.photoCount,
                    videos: selectedGroup.videoCount,
                    size: formatBytes(selectedGroup.totalSizeBytes),
                  })}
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
          <Button variant="glass" size="sm" onClick={() => void addCustomFolder()}>
            <FolderPlus size={15} /> {t("media.addFolder")}
          </Button>
          <Button variant="primary" size="sm" onClick={() => void loadMedia()} disabled={loading}>
            <RefreshCw size={15} className={cn(loading && "animate-spin")} />
            {t("common.refresh")}
          </Button>
        </div>
      </div>

      {/* Dossiers personnalisés éventuels */}
      {(settings.mediaDirs?.length ?? 0) > 0 && !selectedGroup && (
        <div className="flex flex-wrap items-center gap-2 rounded-2xl border border-ink/10 bg-surface/60 px-3.5 py-2.5 text-xs backdrop-blur-md">
          <span className="font-medium text-fg-muted">{t("media.customFolders")} :</span>
          {(settings.mediaDirs ?? []).map((dir) => (
            <span
              key={dir}
              className="inline-flex items-center gap-1.5 rounded-lg border border-ink/10 bg-well px-2.5 py-1 text-fg"
            >
              <span className="max-w-[260px] truncate">{dir}</span>
              <button
                type="button"
                onClick={() => removeCustomFolder(dir)}
                className="text-fg-muted hover:text-rose-500"
                aria-label={t("common.delete")}
              >
                <X size={12} />
              </button>
            </span>
          ))}
        </div>
      )}

      {/* Barre de filtres */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-ink/10 bg-surface/70 p-3 backdrop-blur-xl">
        <div className="flex flex-wrap items-center gap-2">
          {!selectedGroup ? (
            <div className="relative w-64 max-w-full">
              <Search size={15} className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-fg-muted" />
              <input
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder={t("media.searchGame")}
                className="field-input h-9 w-full pl-9 text-xs"
              />
            </div>
          ) : (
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
                  {kind === "all" && `${t("media.filterAll")} (${selectedGroup.items.length})`}
                  {kind === "image" && `${t("media.photos")} (${selectedGroup.photoCount})`}
                  {kind === "video" && `${t("media.videos")} (${selectedGroup.videoCount})`}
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

        {!selectedGroup && (
          <div className="flex items-center gap-2 text-xs">
            <span className="text-fg-muted">{t("games.sortLabel")}</span>
            <select
              value={sortBy}
              onChange={(e) => setSortBy(e.target.value as MediaSort)}
              className="field-input h-8 py-0 text-xs"
            >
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
      ) : selectedGroup ? (
        visibleItems.length === 0 ? (
          <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-dashed border-ink/15 bg-surface/50 py-16 text-center">
            <Camera size={36} className="text-fg-faint" />
            <p className="text-sm font-medium text-fg">{t("media.emptyFiltered")}</p>
          </div>
        ) : (
          <div className="grid grid-cols-1 gap-4 pb-6 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
            {visibleItems.map((item, idx) => (
              <MediaTile key={item.id} item={item} onOpen={() => setViewerIndex(idx)} />
            ))}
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
        <div
          className="fixed inset-0 z-50 flex flex-col bg-black/92 text-white backdrop-blur-xl"
          onClick={() => setViewerIndex(null)}
        >
          {/* Top bar */}
          <div
            className="flex flex-wrap items-center justify-between gap-3 border-b border-white/10 px-5 py-3"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <span className="rounded-md bg-white/10 px-2 py-0.5 text-[11px] font-semibold uppercase">
                  {sourceBadgeLabel(activeItem.source)}
                </span>
                <p className="truncate text-sm font-semibold">{activeItem.fileName}</p>
                <span className="text-xs text-white/60">
                  ({viewerIndex + 1} / {visibleItems.length})
                </span>
              </div>
              <p className="mt-0.5 truncate text-xs text-white/60">
                {activeItem.gameName} · {formatBytes(activeItem.sizeBytes)} ·{" "}
                {activeItem.modified ? formatDateTime(activeItem.modified) : ""}
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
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

          {/* Zone centrale média */}
          <div
            className="relative flex flex-1 items-center justify-center overflow-hidden p-4 sm:p-8"
            onClick={(e) => e.stopPropagation()}
          >
            {visibleItems.length > 1 && (
              <button
                type="button"
                onClick={() =>
                  setViewerIndex((viewerIndex - 1 + visibleItems.length) % visibleItems.length)
                }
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
            <div
              className="flex gap-2 overflow-x-auto border-t border-white/10 px-5 py-3"
              onClick={(e) => e.stopPropagation()}
            >
              {visibleItems.map((it, idx) => (
                <button
                  key={it.id}
                  type="button"
                  onClick={() => setViewerIndex(idx)}
                  className={cn(
                    "relative h-14 w-24 shrink-0 overflow-hidden rounded-lg border-2 transition-all",
                    idx === viewerIndex
                      ? "border-accent scale-105"
                      : "border-white/10 opacity-60 hover:opacity-100",
                  )}
                >
                  {it.kind === "image" ? (
                    <img
                      src={api.mediaUrl(it.path)}
                      alt={it.fileName}
                      className="h-full w-full object-cover"
                    />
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
