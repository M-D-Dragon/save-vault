import { ArrowRight, FileCog, HardDrive, Library, ShieldPlus } from "lucide-react";
import { useApp } from "@/lib/store";
import { formatBytes, timeAgo } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Cover } from "@/components/GameCard";

export default function Dashboard() {
  const { games, scanning, backupGame, openEditor, setPage } = useApp();
  const recent = [...games].sort((a, b) => (b.lastModified ?? 0) - (a.lastModified ?? 0));
  const last = recent[0];
  const totalSize = games.reduce((n, g) => n + g.sizeBytes, 0);
  const editable = games.reduce((n, g) => n + g.editableCount, 0);

  const stats = [
    { icon: Library, label: "Jeux suivis", value: String(games.length) },
    { icon: HardDrive, label: "Espace occupé par les sauvegardes", value: formatBytes(totalSize) },
    { icon: FileCog, label: "Fichiers modifiables", value: String(editable) },
  ];

  return (
    <div className="h-full overflow-y-auto pr-2">
      <h1 className="font-display text-2xl font-semibold">Bon retour</h1>
      <p className="mb-6 text-sm text-zinc-400">
        {scanning ? "Recherche de vos jeux…" : "Sauvegardez avant de jouer, modifiez après."}
      </p>

      {last ? (
        <section className="glass relative overflow-hidden rounded-3xl">
          <Cover name={last.name} className="absolute inset-0 opacity-70 [&_span]:hidden" />
          <div className="absolute inset-0 bg-gradient-to-r from-[#0c0b14] via-[#0c0b14]/80 to-transparent" />
          <div className="relative max-w-xl p-8">
            <p className="text-sm text-neon-soft">Dernière partie · {timeAgo(last.lastModified)}</p>
            <h2 className="mt-2 font-display text-4xl font-bold tracking-tight">{last.name}</h2>
            <p className="mt-2 break-all text-xs text-zinc-400">{last.savePath}</p>
            <div className="mt-6 flex gap-3">
              <Button variant="neon" onClick={() => void backupGame(last)}>
                <ShieldPlus size={16} /> Faire un backup
              </Button>
              <Button variant="glass" disabled={last.editableCount === 0} onClick={() => openEditor(last.id)}>
                Ouvrir dans l'éditeur
              </Button>
            </div>
          </div>
        </section>
      ) : (
        <section className="glass rounded-3xl p-10 text-center">
          <p className="font-display text-xl font-semibold">Aucun jeu pour l'instant</p>
          <p className="mx-auto mt-2 max-w-md text-sm text-zinc-400">
            Ajoutez le dossier de sauvegarde d'un jeu depuis « Mes Jeux » pour le suivre ici.
          </p>
          <Button variant="neon" className="mt-5" onClick={() => setPage("games")}>Aller à Mes Jeux</Button>
        </section>
      )}

      <div className="mt-5 grid grid-cols-3 gap-4">
        {stats.map(({ icon: Icon, label, value }) => (
          <div key={label} className="glass flex items-center gap-4 rounded-2xl p-4">
            <div className="grid h-11 w-11 place-items-center rounded-xl bg-neon/15 text-neon-soft">
              <Icon size={20} />
            </div>
            <div>
              <p className="font-display text-xl font-semibold">{value}</p>
              <p className="text-xs text-zinc-400">{label}</p>
            </div>
          </div>
        ))}
      </div>

      {recent.length > 1 && (
        <section className="mt-8">
          <div className="mb-3 flex items-center justify-between">
            <h2 className="font-display text-lg font-semibold">Modifiés récemment</h2>
            <Button variant="ghost" size="sm" onClick={() => setPage("games")}>
              Tout voir <ArrowRight size={14} />
            </Button>
          </div>
          <div className="glass divide-y divide-white/5 rounded-2xl">
            {recent.slice(1, 6).map((g) => (
              <div key={g.id} className="flex items-center gap-4 px-4 py-3">
                <Cover name={g.name} className="h-10 w-10 shrink-0 rounded-lg [&_span]:text-sm" />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">{g.name}</p>
                  <p className="text-xs text-zinc-400">
                    {formatBytes(g.sizeBytes)} · modifié {timeAgo(g.lastModified)}
                  </p>
                </div>
                <Button variant="ghost" size="sm" onClick={() => void backupGame(g)}>
                  <ShieldPlus size={14} /> Backup
                </Button>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
