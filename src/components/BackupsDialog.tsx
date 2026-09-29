import { useCallback, useEffect, useState } from "react";
import { Archive, RotateCcw, Trash2 } from "lucide-react";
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
    void load();
  }, [load]);

  const restore = async (b: api.BackupInfo) => {
    if (!game) return;
    try {
      await api.restoreBackup(game, b.id, settings.maxBackups);
      toast.success(t("backups.restored"), { description: t("backups.restoredDesc", { name: game.name }) });
      setConfirmId(null);
      await Promise.all([load(), rescan()]);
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
              <p className="text-sm font-medium">{formatDateTime(b.createdAt)}</p>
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
    </Dialog>
  );
}
