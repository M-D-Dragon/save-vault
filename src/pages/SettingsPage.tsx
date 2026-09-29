import { useEffect, useState } from "react";
import { FolderX } from "lucide-react";
import * as api from "@/lib/api";
import { useApp } from "@/lib/store";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";

const LIMITS = [5, 10, 20, 50, 0];

export default function SettingsPage() {
  const { settings, updateSettings } = useApp();
  const [dir, setDir] = useState("");
  useEffect(() => { api.getBackupsDir().then(setDir).catch(() => setDir("")); }, []);

  return (
    <div className="h-full max-w-2xl overflow-y-auto pr-2">
      <h1 className="font-display text-2xl font-semibold">Paramètres</h1>
      <p className="mb-6 text-sm text-zinc-400">Vos réglages sont enregistrés sur cet ordinateur.</p>

      <div className="glass space-y-6 rounded-2xl p-6">
        <div className="flex items-center justify-between gap-6">
          <div>
            <p className="font-medium">Backup avant chaque modification</p>
            <p className="text-sm text-zinc-400">Crée une archive de la sauvegarde avant d'écrire dans un fichier depuis l'éditeur.</p>
          </div>
          <Switch checked={settings.backupBeforeEdit} onCheckedChange={(v) => updateSettings({ backupBeforeEdit: v })} aria-label="Backup avant modification" />
        </div>

        <div>
          <p className="font-medium">Backups conservés par jeu</p>
          <p className="mb-3 text-sm text-zinc-400">Les plus anciens sont supprimés automatiquement.</p>
          <div className="flex gap-2">
            {LIMITS.map((n) => (
              <button key={n} onClick={() => updateSettings({ maxBackups: n })}
                className={cn("rounded-lg border px-4 py-1.5 text-sm transition-colors", settings.maxBackups === n ? "border-neon bg-neon/20 text-white" : "border-white/10 text-zinc-300 hover:bg-white/[0.06]")}>
                {n === 0 ? "Illimité" : n}
              </button>
            ))}
          </div>
        </div>

        <div>
          <p className="font-medium">Dossiers ajoutés manuellement</p>
          {settings.customPaths.length === 0 ? (
            <p className="mt-1 text-sm text-zinc-400">Aucun. Ajoutez-en depuis « Mes Jeux ».</p>
          ) : (
            <ul className="mt-2 space-y-2">
              {settings.customPaths.map((p) => (
                <li key={p} className="flex items-center gap-2 rounded-lg border border-white/10 bg-black/20 px-3 py-2 text-xs">
                  <span className="min-w-0 flex-1 break-all text-zinc-300">{p}</span>
                  <Button variant="ghost" size="icon" aria-label="Ne plus suivre ce dossier" onClick={() => updateSettings({ customPaths: settings.customPaths.filter((x) => x !== p) })}>
                    <FolderX size={15} />
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div>
          <p className="font-medium">Emplacement des backups</p>
          <p className="mt-1 break-all rounded-lg border border-white/10 bg-black/20 px-3 py-2 text-xs text-zinc-300">{dir || "—"}</p>
        </div>
      </div>
    </div>
  );
}
