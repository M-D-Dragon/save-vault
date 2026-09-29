import { useMemo, useState } from "react";
import { FolderPlus, RefreshCw, Search } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { useApp } from "@/lib/store";
import { errMsg } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { GameCard } from "@/components/GameCard";
import { BackupsDialog } from "@/components/BackupsDialog";
import { ImportDialog } from "@/components/ImportDialog";

export default function Games() {
  const { games, scanning, rescan, backupGame, openEditor, settings, updateSettings } = useApp();
  const [query, setQuery] = useState("");
  const [importing, setImporting] = useState<api.DetectedGame | null>(null);
  const [history, setHistory] = useState<api.DetectedGame | null>(null);

  const filtered = useMemo(
    () => games.filter((g) => g.name.toLowerCase().includes(query.trim().toLowerCase())),
    [games, query],
  );

  const addFolder = async () => {
    try {
      const p = await api.pickPath("folder");
      if (!p) return;
      if (settings.customPaths.includes(p)) return toast.info("Ce dossier est déjà suivi.");
      updateSettings({ customPaths: [...settings.customPaths, p] }); // déclenche un nouveau scan
    } catch (e) {
      toast.error("Ajout impossible", { description: errMsg(e) });
    }
  };

  return (
    <div className="flex h-full flex-col">
      <header className="mb-6 flex items-center gap-3">
        <div className="mr-auto">
          <h1 className="font-display text-2xl font-semibold">Mes Jeux</h1>
          <p className="text-sm text-zinc-400">Les dossiers de sauvegarde trouvés sur ce PC.</p>
        </div>
        <div className="relative">
          <Search size={15} className="absolute left-3 top-1/2 -translate-y-1/2 text-zinc-500" />
          <input
            className="field-input w-64 pl-9"
            placeholder="Rechercher un jeu"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            aria-label="Rechercher un jeu"
          />
        </div>
        <Button variant="glass" onClick={addFolder}>
          <FolderPlus size={16} /> Ajouter un dossier
        </Button>
        <Button variant="glass" size="icon" onClick={() => void rescan()} aria-label="Relancer l'analyse" title="Relancer l'analyse">
          <RefreshCw size={16} className={scanning ? "animate-spin" : ""} />
        </Button>
      </header>

      <div className="-mr-2 flex-1 overflow-y-auto pr-2">
        {filtered.length === 0 && !scanning ? (
          <div className="glass mx-auto mt-16 max-w-md rounded-2xl p-8 text-center">
            <p className="font-display text-lg font-semibold">
              {games.length === 0 ? "Aucun jeu détecté" : "Aucun résultat"}
            </p>
            <p className="mt-2 text-sm text-zinc-400">
              {games.length === 0
                ? "Ajoutez le dossier de sauvegarde d'un jeu pour commencer à le suivre."
                : "Essayez un autre nom."}
            </p>
            {games.length === 0 && (
              <Button variant="neon" className="mt-5" onClick={addFolder}>
                <FolderPlus size={16} /> Ajouter un dossier
              </Button>
            )}
          </div>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(290px,1fr))] gap-5 pb-6">
            {filtered.map((g, i) => (
              <GameCard
                key={g.id}
                game={g}
                index={i}
                onBackup={async (game) => {
                  await backupGame(game);
                }}
                onImport={setImporting}
                onEdit={(game) => openEditor(game.id)}
                onHistory={setHistory}
              />
            ))}
          </div>
        )}
      </div>

      <ImportDialog game={importing} onClose={() => setImporting(null)} />
      <BackupsDialog game={history} onClose={() => setHistory(null)} />
    </div>
  );
}
