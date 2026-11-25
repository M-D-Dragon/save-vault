import { useEffect, useState, memo } from "react";
import { motion } from "framer-motion";
import { Copy, Cpu, Download, ExternalLink, FolderOpen, Gamepad2, History, ImagePlus, PencilLine, ShieldPlus, Star, Tag, Trash2, X } from "lucide-react";
import { toast } from "sonner";
import { mediaUrl, openSaveFolder, pickPath, type DetectedGame, type GameSource } from "@/lib/api";
import { errMsg, hashString } from "@/lib/utils";
import { formatBytes, timeAgo, useI18n, type TKey } from "@/lib/i18n";
import { useApp } from "@/lib/store";
import { useTheme } from "@/lib/theme";
import { useSteamCoverUrls } from "@/lib/steam";
import { Button } from "@/components/ui/button";

const SOURCE_KEY: Record<GameSource, TKey> = {
  known: "card.source.known",
  heuristic: "card.source.heuristic",
  custom: "card.source.custom",
};

/** Couverture : jaquette personnalisée locale ou jaquette officielle Steam avec repli sur le dégradé + monogramme. */
export function Cover({
  name,
  steamAppId,
  engine,
  customCoverPath,
  className = "",
  showGradient = false,
}: {
  name: string;
  steamAppId?: number | null;
  engine?: string;
  customCoverPath?: string | null;
  className?: string;
  showGradient?: boolean;
}) {
  const { resolved } = useTheme();
  const light = resolved === "light";
  const { coverUrl, fallbackUrl } = useSteamCoverUrls(name, steamAppId, engine);
  const customSrc = customCoverPath ? mediaUrl(customCoverPath) : null;
  const [src, setSrc] = useState<string | null>(customSrc ?? coverUrl);
  const [imgFailed, setImgFailed] = useState(false);

  useEffect(() => {
    setSrc(customSrc ?? coverUrl);
    setImgFailed(false);
  }, [customSrc, coverUrl]);

  const handleImgError = () => {
    if (src === coverUrl && fallbackUrl && coverUrl !== fallbackUrl) {
      setSrc(fallbackUrl);
    } else {
      setImgFailed(true);
    }
  };

  const hue = hashString(name) % 360;
  const initials = name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0])
    .join("")
    .toUpperCase();

  if (src && !imgFailed) {
    return (
      <div className={`relative overflow-hidden bg-void ${className}`}>
        <img
          src={src}
          alt={name}
          className="h-full w-full object-cover transition-transform duration-500 group-hover:scale-105"
          onError={handleImgError}
          loading="lazy"
          decoding="async"
          referrerPolicy="no-referrer"
        />
        {showGradient && (
          <div className="absolute inset-x-0 bottom-0 h-2/3 bg-gradient-to-t from-surface via-surface/60 to-transparent" />
        )}
      </div>
    );
  }

  return (
    <div
      className={`relative grid place-items-center overflow-hidden ${className}`}
      style={{
        background: light
          ? `radial-gradient(circle at 25% 20%, hsl(${hue} 90% 68% / .7), transparent 58%),
             linear-gradient(140deg, hsl(${hue} 75% 82%), hsl(${(hue + 60) % 360} 80% 90%))`
          : `radial-gradient(circle at 25% 20%, hsl(${hue} 85% 55% / .55), transparent 55%),
             linear-gradient(140deg, hsl(${hue} 60% 22%), hsl(${(hue + 60) % 360} 70% 8%))`,
      }}
    >
      <span
        className={`select-none font-display text-4xl font-bold tracking-tighter ${
          light ? "text-slate-900/70" : "text-white/85 drop-shadow-[0_4px_18px_rgba(0,0,0,.5)]"
        }`}
      >
        {initials}
      </span>
      {showGradient && (
        <div className="absolute inset-x-0 bottom-0 h-1/2 bg-gradient-to-t from-surface to-transparent" />
      )}
    </div>
  );
}

interface Props {
  game: DetectedGame;
  index: number;
  variant?: "grid" | "list";
  onBackup: (g: DetectedGame) => Promise<void> | void;
  onImport: (g: DetectedGame) => void;
  onEdit: (g: DetectedGame) => void;
  onHistory: (g: DetectedGame) => void;
  onDelete: (g: DetectedGame) => void;
}

export const GameCard = memo(function GameCard({
  game,
  index,
  variant = "grid",
  onBackup,
  onImport,
  onEdit,
  onHistory,
  onDelete,
}: Props) {
  const { settings, runningHints, toggleFavoriteGame, toggleGameTag, setCustomCover } = useApp();
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const [tagMenuOpen, setTagMenuOpen] = useState(false);
  const missing = !!game.missing; // sauvegarde supprimée : il ne reste que les backups
  const isFav = (settings.favoriteGameIds ?? []).includes(game.id);
  const customCover = settings.customCovers?.[game.id] ?? null;
  const tags = settings.gameTags?.[game.id] ?? [];
  const normGame = game.name.toLowerCase().replace(/[^a-z0-9]/g, "");
  const isRunning =
    !missing &&
    normGame.length >= 4 &&
    runningHints.some((proc) => proc === normGame || proc.includes(normGame));
  const folderName =
    game.savePath.split(/[\\/]/).filter(Boolean).pop() || t("card.openFolder");

  const pickCustomCover = async (e: React.MouseEvent) => {
    e.stopPropagation();
    const p = await pickPath("file");
    if (p) setCustomCover(game.id, p);
  };

  const openFolder = async (e: React.MouseEvent) => {
    e.stopPropagation();
    if (missing) {
      toast.info(t("card.openFolderMissing"));
      return;
    }
    try {
      await openSaveFolder(game.savePath);
    } catch (err) {
      toast.error(t("card.openFolderFailed"), { description: errMsg(err) });
    }
  };

  const backup = async () => {
    setBusy(true);
    try {
      await onBackup(game);
    } finally {
      setBusy(false);
    }
  };

  if (variant === "list") {
    return (
      <motion.article
        initial={{ opacity: 0, y: 8 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ delay: Math.min(index, 8) * 0.03, duration: 0.25 }}
        className="glass-interactive group flex flex-col sm:flex-row sm:items-center justify-between gap-3 sm:gap-4 p-3 rounded-2xl"
      >
        <div className="flex items-center gap-3 sm:gap-3.5 min-w-0 flex-1">
          <div className="relative aspect-[16/9] w-24 sm:w-28 shrink-0 overflow-hidden rounded-xl bg-void/50 border border-ink/10">
            <Cover
              name={game.name}
              steamAppId={game.steamAppId}
              engine={game.engine}
              customCoverPath={customCover}
              className={`h-full w-full ${missing ? "opacity-60 grayscale" : ""}`}
            />
          </div>

          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => toggleFavoriteGame(game.id)}
                title={isFav ? t("games.unfavorite") : t("games.favorite")}
                aria-label={isFav ? t("games.unfavorite") : t("games.favorite")}
                className="rounded p-0.5 text-fg-muted transition-colors hover:text-amber-400"
              >
                <Star size={14} className={isFav ? "fill-amber-400 text-amber-400" : ""} />
              </button>
              <h3 className="truncate font-display text-sm sm:text-base font-semibold" title={game.name}>
                {game.name}
              </h3>
              <span className="inline-flex items-center gap-1 rounded bg-well px-1.5 py-0.5 text-[10px] font-medium text-fg-muted border border-ink/10">
                <Gamepad2 size={10} className="shrink-0 text-accent-soft" />
                <span>{t(`launcher.${game.launcher}` as TKey)}</span>
              </span>
              <span className="inline-flex items-center gap-1 rounded bg-accent/10 px-1.5 py-0.5 text-[10px] font-medium text-accent-soft border border-accent/20">
                <Cpu size={10} className="shrink-0" />
                <span>{t(`engine.${game.engine}` as TKey)}</span>
              </span>
              {isRunning && (
                <span className="rounded-full bg-emerald-500/15 text-emerald-500 px-2 py-0.5 text-[10px] font-semibold border border-emerald-500/25">
                  ● {t("card.running")}
                </span>
              )}
              {missing && (
                <span className="rounded-full bg-amber-500/15 text-amber-600 dark:text-amber-400 px-2 py-0.5 text-[10px] font-medium border border-amber-500/20">
                  {t("card.missing")}
                </span>
              )}
            </div>

            <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs text-fg-muted">
              <span>{t("card.meta", { count: game.fileCount, size: formatBytes(game.sizeBytes), when: timeAgo(game.lastModified) })}</span>
              <span className="hidden md:inline truncate max-w-sm font-mono text-[11px] text-fg-faint" title={game.savePath}>
                {game.savePath}
              </span>
            </div>
          </div>
        </div>

        <div className="flex items-center gap-1.5 shrink-0 self-end sm:self-center">
          <Button
            variant="primary"
            size="sm"
            onClick={backup}
            disabled={busy || missing}
            title={missing ? t("card.backupMissing") : undefined}
            className="h-8 px-2.5 text-xs gap-1"
          >
            <ShieldPlus size={14} />
            <span className="hidden sm:inline">{busy ? t("card.backupBusy") : t("common.backup")}</span>
          </Button>

          <Button
            variant="glass"
            size="sm"
            onClick={() => onImport(game)}
            title={t("card.importTitle")}
            className="h-8 px-2 text-xs"
          >
            <Download size={14} />
          </Button>

          <Button
            variant="glass"
            size="sm"
            onClick={() => onEdit(game)}
            disabled={game.editableCount === 0}
            title={game.editableCount === 0 ? t("card.editDisabled") : t("card.editOpen")}
            className="h-8 px-2 text-xs"
          >
            <PencilLine size={14} />
          </Button>

          <Button
            variant="ghost"
            size="icon"
            onClick={openFolder}
            title={t("card.openFolder")}
            className="h-8 w-8 text-fg-muted hover:text-fg"
          >
            <FolderOpen size={14} />
          </Button>

          <Button
            variant="ghost"
            size="icon"
            onClick={() => onHistory(game)}
            title={t("card.history")}
            className="h-8 w-8 text-fg-muted hover:text-fg"
          >
            <History size={14} />
          </Button>

          {!missing && (
            <Button
              variant="ghost"
              size="icon"
              className="h-8 w-8 text-fg-muted hover:bg-rose-500/15 hover:text-rose-500"
              onClick={() => onDelete(game)}
              title={t("card.delete")}
            >
              <Trash2 size={14} />
            </Button>
          )}
        </div>
      </motion.article>
    );
  }

  return (
    <motion.article
      initial={{ opacity: 0, y: 14 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ delay: Math.min(index, 8) * 0.04, duration: 0.3 }}
      className="glass-interactive group flex flex-col overflow-hidden rounded-2xl"
    >
      {/* Zone miniature complète (ratio widescreen 16:9 sans rognage excessif) */}
      <div className="relative aspect-[16/9] w-full overflow-hidden bg-void/50 border-b border-ink/5">
        <Cover
          name={game.name}
          steamAppId={game.steamAppId}
          engine={game.engine}
          customCoverPath={customCover}
          className={`h-full w-full ${missing ? "opacity-60 grayscale" : ""}`}
        />
        <div className="pointer-events-none absolute inset-x-0 bottom-0 h-12 bg-gradient-to-t from-void/60 to-transparent" />
        <span
          className={`absolute left-3 top-3 rounded-full border border-ink/10 bg-surface-2/85 px-2.5 py-1 text-[11px] font-medium shadow-sm ${
            missing ? "text-amber-600 dark:text-amber-300" : "text-fg"
          }`}
        >
          {missing ? t("card.missing") : t(SOURCE_KEY[game.source])}
        </span>
        <div className="absolute right-3 top-3 flex items-center gap-1.5">
          {customCover ? (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                setCustomCover(game.id, null);
              }}
              className="rounded-full border border-ink/10 bg-surface-2/85 p-1 text-fg-muted opacity-0 group-hover:opacity-100 hover:text-rose-500 transition-all"
              title={t("card.clearCover")}
            >
              <X size={12} />
            </button>
          ) : (
            <button
              type="button"
              onClick={(e) => void pickCustomCover(e)}
              className="rounded-full border border-ink/10 bg-surface-2/85 p-1 text-fg-muted opacity-0 group-hover:opacity-100 hover:text-accent transition-all"
              title={t("card.customCover")}
            >
              <ImagePlus size={12} />
            </button>
          )}
          <button
            type="button"
            onClick={openFolder}
            className="flex max-w-[150px] items-center gap-1.5 rounded-full border border-ink/10 bg-surface-2/85 px-2.5 py-1 text-[11px] font-medium text-fg shadow-sm transition-all hover:bg-surface hover:text-accent-soft focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-accent"
            title={t("card.openFolderTitle", { path: game.savePath })}
            aria-label={t("card.openFolder")}
          >
            <FolderOpen size={13} className="shrink-0 text-accent-soft" />
            <span className="truncate">{folderName}</span>
          </button>
        </div>
      </div>

      {/* Contenu et contrôles proprement séparés de la jaquette */}
      <div className="flex flex-1 flex-col justify-between p-4">
        <div>
          <div className="flex items-center justify-between gap-2">
            <h3 className="truncate font-display text-base font-semibold" title={game.name}>
              {game.name}
            </h3>
            <button
              type="button"
              onClick={() => toggleFavoriteGame(game.id)}
              title={isFav ? t("games.unfavorite") : t("games.favorite")}
              aria-label={isFav ? t("games.unfavorite") : t("games.favorite")}
              className="shrink-0 rounded-lg p-1 text-fg-muted transition-colors hover:bg-ink/10 hover:text-amber-400"
            >
              <Star size={15} className={isFav ? "fill-amber-400 text-amber-400" : ""} />
            </button>
          </div>
          <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
            <span
              className="inline-flex items-center gap-1 rounded-md bg-well px-2 py-0.5 text-[11px] font-medium text-fg-muted border border-ink/10"
              title={t(`launcher.${game.launcher}` as TKey)}
            >
              <Gamepad2 size={11} className="shrink-0 text-accent-soft" />
              <span>{t(`launcher.${game.launcher}` as TKey)}</span>
            </span>
            <span
              className="inline-flex items-center gap-1 rounded-md bg-accent/10 px-2 py-0.5 text-[11px] font-medium text-accent-soft border border-accent/20"
              title={t(`engine.${game.engine}` as TKey)}
            >
              <Cpu size={11} className="shrink-0" />
              <span>{t(`engine.${game.engine}` as TKey)}</span>
            </span>
            {isRunning && (
              <span className="inline-flex items-center gap-1 rounded-md border border-emerald-500/30 bg-emerald-500/15 px-2 py-0.5 text-[10px] font-semibold text-emerald-500">
                ● {t("card.running")}
              </span>
            )}
            {tags.map((tg) => (
              <button
                key={tg}
                type="button"
                onClick={() => toggleGameTag(game.id, tg)}
                className="inline-flex items-center gap-1 rounded-md border border-ink/15 bg-surface px-1.5 py-0.5 text-[10px] font-medium text-fg-soft hover:border-rose-500/40"
                title={t("common.delete")}
              >
                {tg} ×
              </button>
            ))}
            <div className="relative">
              <button
                type="button"
                onClick={() => setTagMenuOpen((v) => !v)}
                className="inline-flex items-center gap-0.5 rounded-md border border-dashed border-ink/15 px-1.5 py-0.5 text-[10px] text-fg-faint hover:text-fg"
                title={t("card.addTag")}
              >
                <Tag size={10} /> +
              </button>
              {tagMenuOpen && (
                <div className="absolute left-0 top-6 z-20 flex gap-1 rounded-xl border border-ink/15 bg-surface/95 p-1 shadow-xl backdrop-blur-md">
                  {["100%", "NG+", "Moddé"].map((preset) => (
                    <button
                      key={preset}
                      type="button"
                      onClick={() => {
                        toggleGameTag(game.id, preset);
                        setTagMenuOpen(false);
                      }}
                      className="rounded-lg px-2 py-0.5 text-[10px] font-medium hover:bg-accent/20"
                    >
                      {preset}
                    </button>
                  ))}
                </div>
              )}
            </div>
          </div>
          <p className="mt-2 text-xs text-fg-muted">
            {missing
              ? t("card.missingBody")
              : t("card.meta", { count: game.fileCount, size: formatBytes(game.sizeBytes), when: timeAgo(game.lastModified) })}
          </p>
          <div className="mt-2.5 flex items-center justify-between gap-1.5 rounded-lg bg-well/60 px-2.5 py-1 text-[11px] text-fg-muted font-mono border border-ink/5">
            <span className="truncate select-all" title={game.savePath}>
              {game.savePath}
            </span>
            <div className="flex shrink-0 items-center gap-0.5">
              <button
                type="button"
                className="rounded p-1 text-fg-muted hover:bg-ink/10 hover:text-fg transition-colors"
                title={t("card.copyPath")}
                onClick={(e) => {
                  e.stopPropagation();
                  navigator.clipboard.writeText(game.savePath);
                  toast.success(t("card.pathCopied"));
                }}
              >
                <Copy size={12} />
              </button>
              <button
                type="button"
                className="rounded p-1 text-fg-muted hover:bg-ink/10 hover:text-fg transition-colors"
                title={t("card.openFolder")}
                onClick={openFolder}
              >
                <ExternalLink size={12} />
              </button>
            </div>
          </div>
        </div>

        <div className="mt-4 flex flex-wrap items-center gap-2 pt-2 border-t border-ink/5">
          <Button
            variant="primary"
            size="sm"
            className="min-w-[96px] flex-1"
            onClick={backup}
            disabled={busy || missing}
            title={missing ? t("card.backupMissing") : undefined}
          >
            <ShieldPlus size={15} />
            {busy ? t("card.backupBusy") : t("common.backup")}
          </Button>
          <Button variant="glass" size="sm" onClick={() => onImport(game)} title={t("card.importTitle")}>
            <Download size={15} />
            {t("card.import")}
          </Button>
          <Button
            variant="glass"
            size="sm"
            onClick={() => onEdit(game)}
            disabled={game.editableCount === 0}
            title={game.editableCount === 0 ? t("card.editDisabled") : t("card.editOpen")}
          >
            <PencilLine size={15} />
            {t("card.edit")}
          </Button>
          <Button variant="ghost" size="icon" onClick={() => onHistory(game)} title={t("card.history")} aria-label={t("card.history")}>
            <History size={16} />
          </Button>
          {!missing && (
            <Button
              variant="ghost"
              size="icon"
              className="hover:bg-rose-500/15 hover:text-rose-500"
              onClick={() => onDelete(game)}
              title={t("card.delete")}
              aria-label={t("card.delete")}
            >
              <Trash2 size={16} />
            </Button>
          )}
        </div>
      </div>
    </motion.article>
  );
});

