import { useState } from "react";
import { motion } from "framer-motion";
import { Download, History, PencilLine, ShieldPlus, Trash2 } from "lucide-react";
import type { DetectedGame, GameSource } from "@/lib/api";
import { hashString } from "@/lib/utils";
import { formatBytes, timeAgo, useI18n, type TKey } from "@/lib/i18n";
import { useTheme } from "@/lib/theme";
import { Button } from "@/components/ui/button";

const SOURCE_KEY: Record<GameSource, TKey> = {
  known: "card.source.known",
  heuristic: "card.source.heuristic",
  custom: "card.source.custom",
};

/** Couverture provisoire : dégradé + monogramme dérivés du nom du jeu. */
export function Cover({ name, className = "" }: { name: string; className?: string }) {
  const { resolved } = useTheme();
  const light = resolved === "light";
  const hue = hashString(name) % 360;
  const initials = name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0])
    .join("")
    .toUpperCase();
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
        className={`select-none font-display text-6xl font-bold tracking-tighter ${
          light ? "text-slate-900/70" : "text-white/85 drop-shadow-[0_4px_18px_rgba(0,0,0,.5)]"
        }`}
      >
        {initials}
      </span>
      <div className="absolute inset-x-0 bottom-0 h-1/2 bg-gradient-to-t from-surface to-transparent" />
    </div>
  );
}

interface Props {
  game: DetectedGame;
  index: number;
  onBackup: (g: DetectedGame) => Promise<void> | void;
  onImport: (g: DetectedGame) => void;
  onEdit: (g: DetectedGame) => void;
  onHistory: (g: DetectedGame) => void;
  onDelete: (g: DetectedGame) => void;
}

export function GameCard({ game, index, onBackup, onImport, onEdit, onHistory, onDelete }: Props) {
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const missing = !!game.missing; // sauvegarde supprimée : il ne reste que les backups
  const backup = async () => {
    setBusy(true);
    try {
      await onBackup(game);
    } finally {
      setBusy(false);
    }
  };

  return (
    <motion.article
      initial={{ opacity: 0, y: 14 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ delay: Math.min(index, 8) * 0.04, duration: 0.3 }}
      className="glass group overflow-hidden rounded-2xl transition-shadow hover:shadow-glow-lg"
    >
      <div className="relative">
        <Cover name={game.name} className={missing ? "h-36 opacity-60 grayscale" : "h-36"} />
        <span
          className={`glass absolute left-3 top-3 rounded-full px-2.5 py-1 text-[11px] font-medium ${
            missing ? "text-amber-600 dark:text-amber-300" : "text-fg"
          }`}
        >
          {missing ? t("card.missing") : t(SOURCE_KEY[game.source])}
        </span>
      </div>

      <div className="-mt-6 relative p-4 pt-0">
        <h3 className="truncate font-display text-base font-semibold" title={game.name}>
          {game.name}
        </h3>
        <p className="mt-1 text-xs text-fg-muted">
          {missing
            ? t("card.missingBody")
            : t("card.meta", { count: game.fileCount, size: formatBytes(game.sizeBytes), when: timeAgo(game.lastModified) })}
        </p>

        <div className="mt-4 flex flex-wrap items-center gap-2">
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
}

