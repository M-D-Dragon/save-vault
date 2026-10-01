import { useEffect, useMemo, useState } from "react";
import { Archive, CheckSquare, Cpu, Gamepad2, Square } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { errMsg } from "@/lib/utils";
import { formatBytes, useI18n, type TKey } from "@/lib/i18n";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";

interface Props {
  open: boolean;
  onClose: () => void;
  games: api.DetectedGame[];
}

export function GlobalBackupDialog({ open, onClose, games }: Props) {
  const { t } = useI18n();
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);

  const activeGames = useMemo(() => games.filter((g) => !g.missing), [games]);

  useEffect(() => {
    if (open) {
      setSelectedIds(new Set(activeGames.map((g) => g.id)));
    }
  }, [open, activeGames]);

  const toggleGame = (id: string) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  };

  const selectAll = () => setSelectedIds(new Set(activeGames.map((g) => g.id)));
  const deselectAll = () => setSelectedIds(new Set());

  const selectedGames = useMemo(
    () => activeGames.filter((g) => selectedIds.has(g.id)),
    [activeGames, selectedIds]
  );

  const totalSize = useMemo(
    () => selectedGames.reduce((acc, g) => acc + g.sizeBytes, 0),
    [selectedGames]
  );

  const runExport = async () => {
    if (selectedGames.length === 0) {
      toast.info(t("globalBackup.noGames"));
      return;
    }

    try {
      const now = new Date();
      const dateStr = now.toISOString().slice(0, 10).replace(/-/g, "");
      const defaultName = `savevault-all-games-${dateStr}.zip`;
      const dest = await api.pickSavePath(defaultName);
      if (!dest) return;

      setBusy(true);
      await api.exportAllGames(selectedGames, dest);
      toast.success(t("globalBackup.done"), {
        description: t("globalBackup.doneDesc", { count: selectedGames.length }),
      });
      onClose();
    } catch (e) {
      toast.error(t("globalBackup.failed"), { description: errMsg(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(o) => !o && !busy && onClose()}
      title={t("globalBackup.title")}
      description={t("globalBackup.desc")}
    >
      <div className="flex items-center justify-between border-b border-ink/10 pb-3 text-xs">
        <span className="font-medium text-fg">
          {t("globalBackup.summary", { count: selectedGames.length, size: formatBytes(totalSize) })}
        </span>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={selectAll}
            className="flex items-center gap-1 text-fg-muted hover:text-accent-soft transition-colors"
          >
            <CheckSquare size={13} />
            <span>{t("globalBackup.selectAll")}</span>
          </button>
          <span className="text-fg-faint">•</span>
          <button
            type="button"
            onClick={deselectAll}
            className="flex items-center gap-1 text-fg-muted hover:text-rose-500 transition-colors"
          >
            <Square size={13} />
            <span>{t("globalBackup.deselectAll")}</span>
          </button>
        </div>
      </div>

      <div className="mt-3 max-h-[340px] space-y-2 overflow-y-auto pr-1">
        {activeGames.map((game) => {
          const isSelected = selectedIds.has(game.id);
          return (
            <div
              key={game.id}
              onClick={() => !busy && toggleGame(game.id)}
              className={`flex cursor-pointer items-center justify-between rounded-xl border p-3 transition-all ${
                isSelected
                  ? "border-accent/40 bg-accent/5 shadow-sm"
                  : "border-ink/10 bg-well/40 opacity-70 hover:opacity-100"
              }`}
            >
              <div className="flex items-center gap-3 min-w-0">
                <input
                  type="checkbox"
                  checked={isSelected}
                  onChange={() => {}}
                  disabled={busy}
                  className="rounded border-ink/20 text-accent focus:ring-accent"
                />
                <div className="min-w-0">
                  <p className="truncate text-sm font-semibold text-fg">{game.name}</p>
                  <div className="mt-1 flex items-center gap-2 text-xs text-fg-muted">
                    <span className="inline-flex items-center gap-1 rounded bg-well px-1.5 py-0.5 text-[10px] font-medium border border-ink/10">
                      <Gamepad2 size={10} className="text-accent-soft" />
                      {t(`launcher.${game.launcher}` as TKey)}
                    </span>
                    <span className="inline-flex items-center gap-1 rounded bg-accent/10 px-1.5 py-0.5 text-[10px] font-medium text-accent-soft border border-accent/20">
                      <Cpu size={10} />
                      {t(`engine.${game.engine}` as TKey)}
                    </span>
                  </div>
                </div>
              </div>
              <div className="text-right shrink-0 pl-3">
                <p className="text-xs font-mono text-fg">{formatBytes(game.sizeBytes)}</p>
                <p className="text-[11px] text-fg-faint">
                  {game.fileCount} {game.fileCount > 1 ? "fichiers" : "fichier"}
                </p>
              </div>
            </div>
          );
        })}
      </div>

      <div className="mt-6 flex justify-end gap-2 border-t border-ink/5 pt-4">
        <Button variant="ghost" onClick={onClose} disabled={busy}>
          {t("common.cancel")}
        </Button>
        <Button variant="primary" onClick={runExport} disabled={busy || selectedGames.length === 0}>
          <Archive size={16} />
          {busy ? t("globalBackup.running") : t("globalBackup.chooseDest")}
        </Button>
      </div>
    </Dialog>
  );
}
