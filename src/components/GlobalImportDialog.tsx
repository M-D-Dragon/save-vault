import { useEffect, useState } from "react";
import { AlertCircle, CheckCircle2, Cpu, FileArchive, FolderInput, Gamepad2, RefreshCw } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { errMsg } from "@/lib/utils";
import { formatBytes, useI18n, type TKey } from "@/lib/i18n";
import { useApp } from "@/lib/store";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";

interface Props {
  open: boolean;
  onClose: () => void;
}

export function GlobalImportDialog({ open, onClose }: Props) {
  const { t } = useI18n();
  const { settings, rescan } = useApp();
  const [archivePath, setArchivePath] = useState<string | null>(null);
  const [manifest, setManifest] = useState<api.GlobalBackupManifest | null>(null);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) {
      setArchivePath(null);
      setManifest(null);
      setSelectedIds(new Set());
    }
  }, [open]);

  const selectArchive = async () => {
    try {
      const p = await api.pickPath("zip");
      if (!p) return;
      setArchivePath(p);
      setLoading(true);
      const m = await api.inspectGlobalBackup(p);
      setManifest(m);
      setSelectedIds(new Set(m.games.map((g) => g.id)));
    } catch (e) {
      toast.error(t("globalImport.failed"), { description: errMsg(e) });
      setArchivePath(null);
      setManifest(null);
    } finally {
      setLoading(false);
    }
  };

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

  const runImport = async () => {
    if (!archivePath || !manifest) return;
    const selected = Array.from(selectedIds);
    if (selected.length === 0) {
      toast.info(t("globalImport.noGames"));
      return;
    }

    setBusy(true);
    try {
      const report = await api.restoreGlobalBackup(archivePath, selected, settings.maxBackups);
      if (report.errors.length > 0 && report.importedGames === 0) {
        toast.error(t("globalImport.failed"), {
          description: report.errors.join(" • "),
        });
      } else {
        toast.success(t("globalImport.done"), {
          description: t("globalImport.doneDesc", { count: report.importedGames }),
        });
        if (report.errors.length > 0) {
          toast.warning(report.errors.join(" • "));
        }
        await rescan();
        onClose();
      }
    } catch (e) {
      toast.error(t("globalImport.failed"), { description: errMsg(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(o) => !o && !busy && onClose()}
      title={t("globalImport.title")}
      description={t("globalImport.desc")}
    >
      {!manifest ? (
        <div className="flex flex-col items-center justify-center p-8 text-center">
          <div className="grid h-16 w-16 place-items-center rounded-2xl bg-accent/15 text-accent-soft mb-4">
            <FileArchive size={32} />
          </div>
          <p className="font-display text-base font-semibold text-fg">
            {loading ? t("globalImport.inspecting") : t("globalImport.desc")}
          </p>
          <Button
            variant="primary"
            className="mt-5"
            onClick={selectArchive}
            disabled={loading}
          >
            {loading ? (
              <RefreshCw size={16} className="animate-spin" />
            ) : (
              <FolderInput size={16} />
            )}
            {t("globalImport.selectZip")}
          </Button>
        </div>
      ) : (
        <div className="space-y-4">
          <div className="flex items-center justify-between rounded-xl bg-well p-3 border border-ink/10 text-xs">
            <div className="min-w-0 pr-3">
              <p className="truncate font-mono font-medium text-fg">{archivePath}</p>
              <p className="text-fg-muted mt-0.5">
                {t("globalImport.manifestMeta", { count: manifest.games.length })} • {formatBytes(manifest.totalSizeBytes)}
              </p>
            </div>
            <Button variant="glass" size="sm" onClick={selectArchive} disabled={busy}>
              {t("globalImport.changeZip")}
            </Button>
          </div>

          <div className="flex items-start gap-2 rounded-xl bg-accent/10 border border-accent/20 p-3 text-xs text-fg">
            <CheckCircle2 size={16} className="shrink-0 text-accent-soft mt-0.5" />
            <span>{t("globalImport.safetyNote")}</span>
          </div>

          <div className="max-h-[320px] space-y-2 overflow-y-auto pr-1">
            {manifest.games.map((game) => {
              const isSelected = selectedIds.has(game.id);
              const exists = !!game.alreadyExists;

              return (
                <div
                  key={game.id}
                  onClick={() => !busy && toggleGame(game.id)}
                  className={`flex cursor-pointer items-start justify-between rounded-xl border p-3 transition-all ${
                    isSelected
                      ? "border-accent/40 bg-accent/5"
                      : "border-ink/10 bg-well/40 opacity-70 hover:opacity-100"
                  }`}
                >
                  <div className="flex items-start gap-3 min-w-0 flex-1">
                    <input
                      type="checkbox"
                      checked={isSelected}
                      onChange={() => {}}
                      disabled={busy}
                      className="mt-1 rounded border-ink/20 text-accent focus:ring-accent"
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <p className="truncate text-sm font-semibold text-fg">{game.name}</p>
                        <span className="inline-flex items-center gap-1 rounded bg-well px-1.5 py-0.5 text-[10px] font-medium border border-ink/10 text-fg-muted">
                          <Gamepad2 size={10} className="text-accent-soft" />
                          {t(`launcher.${game.launcher}` as TKey)}
                        </span>
                        <span className="inline-flex items-center gap-1 rounded bg-accent/10 px-1.5 py-0.5 text-[10px] font-medium text-accent-soft border border-accent/20">
                          <Cpu size={10} />
                          {t(`engine.${game.engine}` as TKey)}
                        </span>
                      </div>

                      <p className="mt-1 truncate font-mono text-[11px] text-fg-muted" title={game.resolvedTargetPath}>
                        {game.resolvedTargetPath}
                      </p>

                      <div className="mt-1.5 flex items-center gap-1.5 text-[11px]">
                        {exists ? (
                          <span className="inline-flex items-center gap-1 text-amber-500 dark:text-amber-400">
                            <AlertCircle size={12} />
                            {t("globalImport.existsWarning")}
                          </span>
                        ) : (
                          <span className="inline-flex items-center gap-1 text-emerald-500 dark:text-emerald-400">
                            <CheckCircle2 size={12} />
                            {t("globalImport.newFolder")}
                          </span>
                        )}
                      </div>
                    </div>
                  </div>

                  <div className="text-right shrink-0 pl-3">
                    <p className="text-xs font-mono text-fg">{formatBytes(game.sizeBytes)}</p>
                    <p className="text-[11px] text-fg-faint">{game.fileCount} fichiers</p>
                  </div>
                </div>
              );
            })}
          </div>

          <div className="flex justify-end gap-2 border-t border-ink/5 pt-4">
            <Button variant="ghost" onClick={onClose} disabled={busy}>
              {t("common.cancel")}
            </Button>
            <Button
              variant="primary"
              onClick={runImport}
              disabled={busy || selectedIds.size === 0}
            >
              <FolderInput size={16} />
              {busy
                ? t("globalImport.running")
                : t("globalImport.restoreBtn", { count: selectedIds.size })}
            </Button>
          </div>
        </div>
      )}
    </Dialog>
  );
}
