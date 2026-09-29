import { useEffect, useState } from "react";
import { FileArchive, FileText, FolderOpen } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { errMsg } from "@/lib/utils";
import { useApp } from "@/lib/store";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";

export function ImportDialog({ game, onClose }: { game: api.DetectedGame | null; onClose: () => void }) {
  const { settings, rescan } = useApp();
  const [source, setSource] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => setSource(null), [game]);

  const pick = async (kind: "zip" | "folder" | "file") => {
    try {
      const p = await api.pickPath(kind);
      if (p) setSource(p);
    } catch (e) {
      toast.error("Sélection impossible", { description: errMsg(e) });
    }
  };

  const run = async () => {
    if (!game || !source) return;
    setBusy(true);
    try {
      await api.importSave(game, source, settings.maxBackups);
      toast.success("Sauvegarde importée", { description: `${game.name} · l'ancienne version est dans vos backups` });
      onClose();
      await rescan();
    } catch (e) {
      toast.error("Import impossible", { description: errMsg(e) });
    } finally {
      setBusy(false);
    }
  };

  const options = [
    { kind: "zip" as const, icon: FileArchive, label: "Archive .zip" },
    { kind: "folder" as const, icon: FolderOpen, label: "Dossier" },
    { kind: "file" as const, icon: FileText, label: "Fichier seul" },
  ];

  return (
    <Dialog
      open={!!game}
      onOpenChange={(o) => !o && onClose()}
      title={`Importer une sauvegarde · ${game?.name ?? ""}`}
      description="Choisissez ce que vous avez téléchargé. Fermez le jeu avant d'importer."
    >
      <div className="grid grid-cols-3 gap-2">
        {options.map(({ kind, icon: Icon, label }) => (
          <button
            key={kind}
            onClick={() => pick(kind)}
            className="flex flex-col items-center gap-2 rounded-xl border border-white/10 bg-white/[0.04] p-4 text-sm transition-colors hover:border-neon/50 hover:bg-neon/10"
          >
            <Icon size={22} className="text-neon-soft" />
            {label}
          </button>
        ))}
      </div>

      {source && (
        <p className="mt-4 break-all rounded-lg border border-white/10 bg-black/30 px-3 py-2 text-xs text-zinc-300">{source}</p>
      )}
      <p className="mt-3 text-xs text-zinc-500">
        Un backup de la sauvegarde actuelle est créé automatiquement avant le remplacement.
      </p>

      <div className="mt-5 flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose}>Annuler</Button>
        <Button variant="neon" onClick={run} disabled={!source || busy}>
          {busy ? "Import en cours…" : "Importer"}
        </Button>
      </div>
    </Dialog>
  );
}
