import { useState } from "react";
import { motion } from "framer-motion";
import { Download, History, PencilLine, ShieldPlus } from "lucide-react";
import type { DetectedGame, GameSource } from "@/lib/api";
import { formatBytes, hashString, timeAgo } from "@/lib/utils";
import { Button } from "@/components/ui/button";

const SOURCE_LABEL: Record<GameSource, string> = {
  known: "Jeu reconnu",
  heuristic: "Détecté automatiquement",
  custom: "Dossier perso",
};

/** Couverture provisoire : dégradé + monogramme dérivés du nom du jeu. */
export function Cover({ name, className = "" }: { name: string; className?: string }) {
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
        background: `radial-gradient(circle at 25% 20%, hsl(${hue} 85% 55% / .55), transparent 55%),
                     linear-gradient(140deg, hsl(${hue} 60% 22%), hsl(${(hue + 60) % 360} 70% 8%))`,
      }}
    >
      <span className="select-none font-display text-6xl font-bold tracking-tighter text-white/85 drop-shadow-[0_4px_18px_rgba(0,0,0,.5)]">
        {initials}
      </span>
      <div className="absolute inset-x-0 bottom-0 h-1/2 bg-gradient-to-t from-[#0d0c16] to-transparent" />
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
}

export function GameCard({ game, index, onBackup, onImport, onEdit, onHistory }: Props) {
  const [busy, setBusy] = useState(false);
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
      className="glass group overflow-hidden rounded-2xl transition-shadow hover:shadow-[0_0_0_1px_rgba(139,92,246,.45),0_18px_40px_-16px_rgba(139,92,246,.5)]"
    >
      <div className="relative">
        <Cover name={game.name} className="h-36" />
        <span className="glass absolute left-3 top-3 rounded-full px-2.5 py-1 text-[11px] font-medium text-zinc-200">
          {SOURCE_LABEL[game.source]}
        </span>
      </div>

      <div className="-mt-6 relative p-4 pt-0">
        <h3 className="truncate font-display text-base font-semibold" title={game.name}>
          {game.name}
        </h3>
        <p className="mt-1 text-xs text-zinc-400">
          {game.fileCount} fichier{game.fileCount > 1 ? "s" : ""} · {formatBytes(game.sizeBytes)} · modifié {timeAgo(game.lastModified)}
        </p>

        <div className="mt-4 flex items-center gap-2">
          <Button variant="neon" size="sm" className="flex-1" onClick={backup} disabled={busy}>
            <ShieldPlus size={15} />
            {busy ? "Backup…" : "Backup"}
          </Button>
          <Button variant="glass" size="sm" onClick={() => onImport(game)} title="Importer une sauvegarde">
            <Download size={15} />
            Importer
          </Button>
          <Button
            variant="glass"
            size="sm"
            onClick={() => onEdit(game)}
            disabled={game.editableCount === 0}
            title={game.editableCount === 0 ? "Aucun fichier .json ou .ini éditable" : "Ouvrir dans l'éditeur"}
          >
            <PencilLine size={15} />
            Éditer
          </Button>
          <Button variant="ghost" size="icon" onClick={() => onHistory(game)} title="Historique des backups" aria-label="Historique des backups">
            <History size={16} />
          </Button>
        </div>
      </div>
    </motion.article>
  );
}

