import { useCallback, useEffect, useState } from "react";
import { Archive, Pin, RotateCcw, Trash2 } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { errMsg } from "@/lib/utils";
import { backupLabel, formatBytes, formatDateTime, tr, useI18n } from "@/lib/i18n";
import { useApp } from "@/lib/store";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";

export function BackupsDialog({ game, onClose }: { game: api.DetectedGame | null; onClose: () => void }) {
  const { settings, rescan } = useApp();
  const { t } = useI18n();
  const [items, setItems] = useState<api.BackupInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const [confirmAll, setConfirmAll] = useState(false);

  const load = useCallback(async () => {
    if (!game) return;
    setLoading(true);
    try {
      setItems(await api.listBackups(game.id));
    } catch (e) {
      toast.error(tr("backups.readFailed"), { description: errMsg(e) });
    } finally {
      setLoading(false);
    }
  }, [game]);

  useEffect(() => {
    setConfirmId(null);
    setConfirmAll(false);
    void load();
  }, [load]);

  const togglePin = async (b: api.BackupInfo) => {
    if (!game) return;
    try {
      const next = await api.togglePinBackup(game.id, b.id);
      setItems((prev) => prev.map((it) => (it.id === b.id ? { ...it, pinned: next } : it)));
      toast.success(next ? t("backups.pinnedDone") : t("backups.unpinnedDone"));
    } catch (e) {
      toast.error(t("common.error"), { description: errMsg(e) });
    }
  };

  const restore = async (b: api.BackupInfo) => {
    if (!game) return;
    try {
      await api.restoreBackup(game, b.id, settings.maxBackups);
      toast.success(t("backups.restored"), { description: t("backups.restoredDesc", { name: game.name }) });
      setConfirmId(null);
      await Promise.all([load(), rescan()]);
      if (game.missing) onClose(); // la sauvegarde est de retour : la carte redevient normale
    } catch (e) {
      toast.error(t("backups.restoreFailed"), { description: errMsg(e) });
    }
  };

  const remove = async (b: api.BackupInfo) => {
    if (!game) return;
    try {
      await api.deleteBackup(game.id, b.id);
      toast.success(t("backups.deleted"));
      await load();
      // Dernier backup d'un jeu dont la sauvegarde n'existe plus : la carte disparaît.
      if (game.missing && items.length <= 1) {
        await rescan();
        onClose();
      }
    } catch (e) {
      toast.error(t("backups.deleteFailed"), { description: errMsg(e) });
    }
  };

  const removeAll = async () => {
    if (!game) return;
    try {
      await api.deleteAllBackups(game.id);
      toast.success(t("backups.deleteAllDone"));
      setConfirmAll(false);
      await Promise.all([load(), rescan()]);
      if (game.missing) onClose();
    } catch (e) {
      toast.error(t("backups.deleteFailed"), { description: errMsg(e) });
    }
  };

  return (
    <Dialog
      open={!!game}
      onOpenChange={(o) => !o && onClose()}
      title={t("backups.title", { name: game?.name ?? "" })}
      description={t("backups.desc")}
    >
      <div className="max-h-[50vh] space-y-2 overflow-y-auto pr-1">
        {loading && <p className="py-6 text-center text-sm text-fg-muted">{t("common.loading")}</p>}
        {!loading && items.length === 0 && (
          <div className="flex flex-col items-center gap-2 py-8 text-center text-sm text-fg-muted">
            <Archive size={28} className="text-fg-faint" />
            {t("backups.empty")}
          </div>
        )}
        {items.map((b) => (
          <div key={b.id} className="flex items-center gap-3 rounded-xl border border-ink/10 bg-well px-3 py-2.5">
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-2">
                <p className="text-sm font-medium">{formatDateTime(b.createdAt)}</p>
                {b.pinned && (
                  <span className="inline-flex items-center gap-1 rounded-md border border-amber-500/35 bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-amber-600 dark:text-amber-300">
                    <Pin size={10} /> {t("backups.pinned")}
                  </span>
                )}
              </div>
              <p className="truncate text-xs text-fg-muted">
                {backupLabel(b.label)} · {formatBytes(b.sizeBytes)}
              </p>
            </div>
            {confirmId === b.id ? (
              <>
                <Button variant="primary" size="sm" onClick={() => restore(b)}>{t("common.confirm")}</Button>
                <Button variant="ghost" size="sm" onClick={() => setConfirmId(null)}>{t("common.cancel")}</Button>
              </>
            ) : (
              <>
                <Button
                  variant="ghost"
                  size="icon"
                  onClick={() => void togglePin(b)}
                  aria-label={b.pinned ? t("backups.unpin") : t("backups.pin")}
                  title={b.pinned ? t("backups.unpin") : t("backups.pin")}
                  className={b.pinned ? "text-amber-500 hover:text-amber-400" : "text-fg-muted hover:text-fg"}
                >
                  <Pin size={15} className={b.pinned ? "fill-amber-400/40" : ""} />
                </Button>
                <Button variant="glass" size="sm" onClick={() => setConfirmId(b.id)}>
                  <RotateCcw size={14} /> {t("backups.restore")}
                </Button>
                <Button variant="ghost" size="icon" onClick={() => remove(b)} aria-label={t("backups.delete")}>
                  <Trash2 size={15} />
                </Button>
              </>
            )}
          </div>
        ))}
      </div>

      {items.length > 0 && (
        <div className="mt-4 flex items-center justify-end gap-2 border-t border-ink/10 pt-3">
          {confirmAll ? (
            <>
              <span className="mr-auto text-xs text-rose-700 dark:text-rose-200">
                {t("backups.deleteAllAsk", { count: items.length })}
              </span>
              <Button variant="danger" size="sm" onClick={removeAll}>{t("common.confirm")}</Button>
              <Button variant="ghost" size="sm" onClick={() => setConfirmAll(false)}>{t("common.cancel")}</Button>
            </>
          ) : (
            <Button variant="ghost" size="sm" onClick={() => setConfirmAll(true)}>
              <Trash2 size={14} /> {t("backups.deleteAll")}
            </Button>
          )}
        </div>
      )}
    </Dialog>
  );
}
