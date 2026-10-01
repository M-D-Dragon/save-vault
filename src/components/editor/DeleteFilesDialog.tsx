import { useEffect, useMemo, useState } from "react";
import { FileJson, Trash2, TriangleAlert } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { errMsg } from "@/lib/utils";
import { formatBytes, useI18n } from "@/lib/i18n";
import { useApp } from "@/lib/store";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Switch } from "@/components/ui/switch";

interface Props {
  game: api.DetectedGame | null;
  files: api.EditableFile[];
  open: boolean;
  onClose: () => void;
  onDeleted: () => void;
}

/** Boîte de dialogue de confirmation pour supprimer un ou plusieurs fichiers de sauvegarde ciblés. */
export function DeleteFilesDialog({ game, files, open, onClose, onDeleted }: Props) {
  const { settings } = useApp();
  const { t } = useI18n();
  const [backupFirst, setBackupFirst] = useState(true);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (open) {
      setBackupFirst(true);
      setBusy(false);
    }
  }, [open, files]);

  const totalSize = useMemo(() => files.reduce((acc, f) => acc + f.sizeBytes, 0), [files]);

  const run = async () => {
    if (!game || files.length === 0) return;
    setBusy(true);
    try {
      const filePaths = files.map((f) => f.path);
      const count = await api.deleteSaveFiles(game, filePaths, backupFirst, settings.maxBackups);
      toast.success(t("editor.deleteFilesSuccess", { count: count || files.length }));
      onClose();
      onDeleted();
    } catch (e) {
      toast.error(t("editor.deleteFilesFailed"), { description: errMsg(e) });
    } finally {
      setBusy(false);
    }
  };

  if (!game || files.length === 0) return null;

  return (
    <Dialog
      open={open}
      onOpenChange={(o) => !o && !busy && onClose()}
      title={t("editor.deleteFilesTitle", { name: game.name })}
      description={t("editor.deleteFilesDesc")}
    >
      <div className="rounded-xl border border-ink/10 bg-well px-3 py-2.5">
        <p className="text-sm font-medium">
          {t("editor.deleteFilesSummary", { count: files.length, size: formatBytes(totalSize) })}
        </p>
        <div className="mt-2 max-h-40 space-y-1 overflow-y-auto pr-1">
          {files.map((f) => (
            <div
              key={f.path}
              className="flex items-center justify-between gap-2 rounded-lg bg-ink/[0.03] px-2.5 py-1.5 text-xs"
            >
              <div className="flex items-center gap-2 min-w-0">
                <FileJson size={13} className="shrink-0 text-accent-soft" />
                <span className="truncate font-mono text-fg-soft" title={f.relative}>
                  {f.relative}
                </span>
              </div>
              <span className="shrink-0 text-[11px] text-fg-faint">{formatBytes(f.sizeBytes)}</span>
            </div>
          ))}
        </div>
      </div>

      <p className="mt-3 flex items-start gap-2 text-xs text-fg-muted">
        <TriangleAlert size={14} className="mt-0.5 shrink-0 text-amber-500" />
        {t("delete.closeGame")}
      </p>

      <label className="mt-4 flex cursor-pointer items-start gap-3 rounded-xl border border-ink/10 bg-ink/[0.04] p-3">
        <Switch checked={backupFirst} onCheckedChange={setBackupFirst} disabled={busy} className="mt-0.5" />
        <span>
          <span className="block text-sm font-medium">{t("editor.deleteFilesBackup")}</span>
          <span className="block text-xs text-fg-muted">{t("editor.deleteFilesBackupHint")}</span>
        </span>
      </label>

      {!backupFirst && (
        <p
          role="alert"
          className="mt-3 flex items-start gap-2 rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-200"
        >
          <TriangleAlert size={14} className="mt-0.5 shrink-0" />
          {t("editor.deleteFilesWarning")}
        </p>
      )}

      <div className="mt-5 flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose} disabled={busy}>
          {t("common.cancel")}
        </Button>
        <Button variant="danger" onClick={run} disabled={busy}>
          <Trash2 size={15} />
          {busy
            ? t("editor.deleteFilesRunning")
            : backupFirst
              ? t("editor.deleteFilesConfirm")
              : t("editor.deleteFilesConfirmForever")}
        </Button>
      </div>
    </Dialog>
  );
}
