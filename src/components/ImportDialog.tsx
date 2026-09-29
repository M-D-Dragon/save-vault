import { useEffect, useState } from "react";
import { FileArchive, FileText, FolderOpen } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { errMsg } from "@/lib/utils";
import { useI18n, type TKey } from "@/lib/i18n";
import { useApp } from "@/lib/store";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";

export function ImportDialog({ game, onClose }: { game: api.DetectedGame | null; onClose: () => void }) {
  const { settings, rescan } = useApp();
  const { t } = useI18n();
  const [source, setSource] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => setSource(null), [game]);

  const pick = async (kind: "zip" | "folder" | "file") => {
    try {
      const p = await api.pickPath(kind);
      if (p) setSource(p);
    } catch (e) {
      toast.error(t("import.pickFailed"), { description: errMsg(e) });
    }
  };

  const run = async () => {
    if (!game || !source) return;
    setBusy(true);
    try {
      await api.importSave(game, source, settings.maxBackups);
      toast.success(t("import.done"), { description: t("import.doneDesc", { name: game.name }) });
      onClose();
      await rescan();
    } catch (e) {
      toast.error(t("import.failed"), { description: errMsg(e) });
    } finally {
      setBusy(false);
    }
  };

  const options: { kind: "zip" | "folder" | "file"; icon: typeof FileText; label: TKey }[] = [
    { kind: "zip", icon: FileArchive, label: "import.zip" },
    { kind: "folder", icon: FolderOpen, label: "import.folder" },
    { kind: "file", icon: FileText, label: "import.file" },
  ];

  return (
    <Dialog
      open={!!game}
      onOpenChange={(o) => !o && onClose()}
      title={t("import.title", { name: game?.name ?? "" })}
      description={t("import.desc")}
    >
      <div className="grid grid-cols-3 gap-2">
        {options.map(({ kind, icon: Icon, label }) => (
          <button
            key={kind}
            onClick={() => pick(kind)}
            className="flex flex-col items-center gap-2 rounded-xl border border-ink/10 bg-ink/[0.04] p-4 text-sm transition-colors hover:border-accent/50 hover:bg-accent/10"
          >
            <Icon size={22} className="text-accent-soft" />
            {t(label)}
          </button>
        ))}
      </div>

      {source && (
        <p className="mt-4 break-all rounded-lg border border-ink/10 bg-well-strong px-3 py-2 text-xs text-fg-soft">{source}</p>
      )}
      <p className="mt-3 text-xs text-fg-faint">
        {t("import.note")}
      </p>

      <div className="mt-5 flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose}>{t("common.cancel")}</Button>
        <Button variant="primary" onClick={run} disabled={!source || busy}>
          {busy ? t("import.running") : t("card.import")}
        </Button>
      </div>
    </Dialog>
  );
}
