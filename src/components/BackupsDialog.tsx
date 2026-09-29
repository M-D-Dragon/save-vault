import { useCallback, useEffect, useState } from "react";
import { Archive, RotateCcw, Trash2 } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { errMsg, formatBytes, formatDateTime } from "@/lib/utils";
import { useApp } from "@/lib/store";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";

export function BackupsDialog({ game, onClose }: { game: api.DetectedGame | null; onClose: () => void }) {
  const { settings, rescan } = useApp();
  const [items, setItems] = useState<api.BackupInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [confirmId, setConfirmId] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!game) return;
    setLoading(true);
    try {
      setItems(await api.listBackups(game.id));
    } catch (e) {
      toast.error("Lecture des backups impossible", { description: errMsg(e) });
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
      toast.success("Sauvegarde restaurée", { description: `${game.name} · l'état précédent a été sauvegardé` });
      setConfirmId(null);
      await Promise.all([load(), rescan()]);
    } catch (e) {
      toast.error("Restauration impossible", { description: errMsg(e) });
    }
  };

  const remove = async (b: api.BackupInfo) => {
    if (!game) return;
    try {
      await api.deleteBackup(game.id, b.id);
      toast.success("Backup supprimé");
      await load();
    } catch (e) {
      toast.error("Suppression impossible", { description: errMsg(e) });
    }
  };

  return (
    <Dialog
      open={!!game}
      onOpenChange={(o) => !o && onClose()}
      title={`Backups · ${game?.name ?? ""}`}
      description="Restaurer remplace la sauvegarde actuelle. Son état est d'abord archivé."
    >
      <div className="max-h-[50vh] space-y-2 overflow-y-auto pr-1">
        {loading && <p className="py-6 text-center text-sm text-zinc-400">Chargement…</p>}
        {!loading && items.length === 0 && (
          <div className="flex flex-col items-center gap-2 py-8 text-center text-sm text-zinc-400">
            <Archive size={28} className="text-zinc-500" />
            Aucun backup pour ce jeu. Utilisez « Backup » sur sa carte pour en créer un.
          </div>
        )}
        {items.map((b) => (
          <div key={b.id} className="flex items-center gap-3 rounded-xl border border-white/10 bg-black/20 px-3 py-2.5">
            <div className="min-w-0 flex-1">
              <p className="text-sm font-medium">{formatDateTime(b.createdAt)}</p>
              <p className="truncate text-xs text-zinc-400">
                {b.label.replace(/-/g, " ")} · {formatBytes(b.sizeBytes)}
              </p>
            </div>
            {confirmId === b.id ? (
              <>
                <Button variant="neon" size="sm" onClick={() => restore(b)}>Confirmer</Button>
                <Button variant="ghost" size="sm" onClick={() => setConfirmId(null)}>Annuler</Button>
              </>
            ) : (
              <>
                <Button variant="glass" size="sm" onClick={() => setConfirmId(b.id)}>
                  <RotateCcw size={14} /> Restaurer
                </Button>
                <Button variant="ghost" size="icon" onClick={() => remove(b)} aria-label="Supprimer ce backup">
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
