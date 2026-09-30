import { useEffect, useState } from "react";
import { Trash2, TriangleAlert } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { errMsg } from "@/lib/utils";
import { formatBytes, useI18n } from "@/lib/i18n";
import { useApp } from "@/lib/store";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Switch } from "@/components/ui/switch";

/** Suppression de la sauvegarde complète d'un jeu. Un backup préalable est proposé (et coché par défaut). */
export function DeleteSaveDialog({ game, onClose }: { game: api.DetectedGame | null; onClose: () => void }) {
  const { settings, rescan } = useApp();
  const { t } = useI18n();
  const [backupFirst, setBackupFirst] = useState(true);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setBackupFirst(true);
    setBusy(false);
  }, [game]);

  const run = async () => {
    if (!game) return;
    setBusy(true);
    try {
      await api.deleteSave(game, backupFirst, settings.maxBackups);
      toast.success(t("delete.done"), {
        description: t(backupFirst ? "delete.doneBackup" : "delete.doneForever", { name: game.name }),
      });
      onClose();
      await rescan();
    } catch (e) {
      toast.error(t("delete.failed"), { description: errMsg(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={!!game}
      onOpenChange={(o) => !o && !busy && onClose()}
      title={t("delete.title", { name: game?.name ?? "" })}
      description={t("delete.desc")}
    >
      {game && (
        <>
          <div className="rounded-xl border border-ink/10 bg-well px-3 py-2.5">
            <p className="text-sm font-medium">
              {t("delete.summary", { count: game.fileCount, size: formatBytes(game.sizeBytes) })}
            </p>
            <p className="mt-1 break-all text-xs text-fg-muted">{game.savePath}</p>
          </div>

          <p className="mt-3 flex items-start gap-2 text-xs text-fg-muted">
            <TriangleAlert size={14} className="mt-0.5 shrink-0 text-amber-500" />
            {t("delete.closeGame")}
          </p>

          <label className="mt-4 flex cursor-pointer items-start gap-3 rounded-xl border border-ink/10 bg-ink/[0.04] p-3">
            <Switch checked={backupFirst} onCheckedChange={setBackupFirst} disabled={busy} className="mt-0.5" />
            <span>
              <span className="block text-sm font-medium">{t("delete.backupFirst")}</span>
              <span className="block text-xs text-fg-muted">{t("delete.backupFirstHint")}</span>
            </span>
          </label>

          {!backupFirst && (
            <p
              role="alert"
              className="mt-3 flex items-start gap-2 rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-200"
            >
              <TriangleAlert size={14} className="mt-0.5 shrink-0" />
              {t("delete.noBackupWarn")}
            </p>
          )}

          <div className="mt-5 flex justify-end gap-2">
            <Button variant="ghost" onClick={onClose} disabled={busy}>
              {t("common.cancel")}
            </Button>
            <Button variant="danger" onClick={run} disabled={busy}>
              <Trash2 size={15} />
              {busy ? t("delete.running") : backupFirst ? t("delete.action") : t("delete.actionForever")}
            </Button>
          </div>
        </>
      )}
    </Dialog>
  );
}
