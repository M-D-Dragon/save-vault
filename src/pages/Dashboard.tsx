import { useMemo, useState } from "react";
import { Archive, ArrowRight, Cpu, FileCog, FolderInput, Gamepad2, HardDrive, Library, ShieldPlus } from "lucide-react";
import { useApp } from "@/lib/store";
import { formatBytes, timeAgo, useI18n, type TKey } from "@/lib/i18n";
import { Button } from "@/components/ui/button";
import { Cover } from "@/components/GameCard";
import { GlobalBackupDialog } from "@/components/GlobalBackupDialog";
import { GlobalImportDialog } from "@/components/GlobalImportDialog";

export default function Dashboard() {
  const { games: allGames, scanning, backupGame, openEditor, setPage } = useApp();
  const { t } = useI18n();
  const [globalBackupOpen, setGlobalBackupOpen] = useState(false);
  const [globalImportOpen, setGlobalImportOpen] = useState(false);
  const games = useMemo(() => allGames.filter((g) => !g.missing), [allGames]);
  const recent = useMemo(() => [...games].sort((a, b) => (b.lastModified ?? 0) - (a.lastModified ?? 0)), [games]);
  const last = recent[0];
  const totalSize = useMemo(() => games.reduce((n, g) => n + g.sizeBytes, 0), [games]);
  const editable = useMemo(() => games.reduce((n, g) => n + g.editableCount, 0), [games]);

  const stats = [
    { icon: Library, label: t("dash.statGames"), value: String(games.length) },
    { icon: HardDrive, label: t("dash.statSize"), value: formatBytes(totalSize) },
    { icon: FileCog, label: t("dash.statEditable"), value: String(editable) },
  ];

  return (
    <div className="h-full overflow-y-auto pr-2">
      <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="font-display text-2xl font-semibold">{t("dash.title")}</h1>
          <p className="text-sm text-fg-muted">
            {scanning ? t("dash.subtitleScanning") : t("dash.subtitle")}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="glass" size="sm" onClick={() => setGlobalBackupOpen(true)} disabled={games.length === 0}>
            <Archive size={15} className="text-accent-soft" />
            {t("globalBackup.btn")}
          </Button>
          <Button variant="glass" size="sm" onClick={() => setGlobalImportOpen(true)}>
            <FolderInput size={15} />
            {t("globalImport.btn")}
          </Button>
        </div>
      </div>

      {last ? (
        <section className="glass relative overflow-hidden rounded-2xl p-5 sm:p-6 transition-all">
          <div className="relative flex flex-col-reverse md:flex-row items-center justify-between gap-5 sm:gap-6">
            <div className="min-w-0 flex-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="glass inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium text-accent-soft">
                  {t("dash.lastPlayed", { when: timeAgo(last.lastModified) })}
                </span>
                <span className="inline-flex items-center gap-1 rounded bg-well px-2 py-0.5 text-xs font-medium text-fg-muted border border-ink/10">
                  <Gamepad2 size={11} className="text-accent-soft" />
                  {t(`launcher.${last.launcher}` as TKey)}
                </span>
                <span className="inline-flex items-center gap-1 rounded bg-accent/10 px-2 py-0.5 text-xs font-medium text-accent-soft border border-accent/20">
                  <Cpu size={11} />
                  {t(`engine.${last.engine}` as TKey)}
                </span>
              </div>
              <h2 className="mt-2.5 truncate font-display text-2xl font-bold tracking-tight text-fg" title={last.name}>
                {last.name}
              </h2>
              <p className="mt-1 truncate text-xs text-fg-muted font-mono" title={last.savePath}>
                {last.savePath}
              </p>
              <div className="mt-4 flex flex-wrap items-center gap-3">
                <Button variant="primary" size="sm" onClick={() => void backupGame(last)}>
                  <ShieldPlus size={15} /> {t("dash.makeBackup")}
                </Button>
                <Button variant="glass" size="sm" disabled={last.editableCount === 0} onClick={() => openEditor(last.id)}>
                  {t("dash.openEditor")}
                </Button>
              </div>
            </div>

            {/* Miniature du jeu : taille maîtrisée, nette et au ratio 16:9 */}
            <div className="relative aspect-[16/9] w-full max-w-[260px] sm:max-w-[300px] shrink-0 overflow-hidden rounded-xl border border-ink/10 shadow-md group">
              <Cover
                name={last.name}
                steamAppId={last.steamAppId}
                engine={last.engine}
                className="h-full w-full transition-transform duration-500 group-hover:scale-105"
              />
            </div>
          </div>
        </section>
      ) : (
        <section className="glass rounded-3xl p-10 text-center">
          <p className="font-display text-xl font-semibold">{t("dash.emptyTitle")}</p>
          <p className="mx-auto mt-2 max-w-md text-sm text-fg-muted">
            {t("dash.emptyBody")}
          </p>
          <Button variant="primary" className="mt-5" onClick={() => setPage("games")}>{t("dash.goGames")}</Button>
        </section>
      )}

      <div className="mt-4 sm:mt-5 grid grid-cols-1 sm:grid-cols-3 gap-3 sm:gap-4">
        {stats.map(({ icon: Icon, label, value }) => (
          <div key={label} className="glass flex items-center gap-3.5 sm:gap-4 rounded-2xl p-3.5 sm:p-4">
            <div className="grid h-10 w-10 sm:h-11 sm:w-11 place-items-center rounded-xl bg-accent/15 text-accent-soft shrink-0">
              <Icon size={18} className="sm:w-5 sm:h-5" />
            </div>
            <div className="min-w-0">
              <p className="font-display text-lg sm:text-xl font-semibold leading-tight">{value}</p>
              <p className="text-xs text-fg-muted truncate">{label}</p>
            </div>
          </div>
        ))}
      </div>

      {recent.length > 1 && (
        <section className="mt-8">
          <div className="mb-3 flex items-center justify-between">
            <h2 className="font-display text-lg font-semibold">{t("dash.recent")}</h2>
            <Button variant="ghost" size="sm" onClick={() => setPage("games")}>
              {t("dash.seeAll")} <ArrowRight size={14} />
            </Button>
          </div>
          <div className="glass divide-y divide-ink/5 rounded-2xl">
            {recent.slice(1, 6).map((g) => (
              <div key={g.id} className="flex items-center gap-4 px-4 py-3">
                <Cover name={g.name} steamAppId={g.steamAppId} engine={g.engine} className="h-10 w-10 shrink-0 rounded-lg [&_span]:text-sm" />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <p className="truncate text-sm font-medium">{g.name}</p>
                    <span className="inline-flex items-center gap-1 rounded bg-well px-1.5 py-0.2 text-[10px] font-medium text-fg-muted border border-ink/10">
                      <Gamepad2 size={9} className="text-accent-soft" />
                      {t(`launcher.${g.launcher}` as TKey)}
                    </span>
                    <span className="inline-flex items-center gap-1 rounded bg-accent/10 px-1.5 py-0.2 text-[10px] font-medium text-accent-soft border border-accent/20">
                      <Cpu size={9} />
                      {t(`engine.${g.engine}` as TKey)}
                    </span>
                  </div>
                  <p className="text-xs text-fg-muted mt-0.5">
                    {t("dash.modifiedMeta", { size: formatBytes(g.sizeBytes), when: timeAgo(g.lastModified) })}
                  </p>
                </div>
                <Button variant="ghost" size="sm" onClick={() => void backupGame(g)}>
                  <ShieldPlus size={14} /> {t("common.backup")}
                </Button>
              </div>
            ))}
          </div>
        </section>
      )}

      <GlobalBackupDialog open={globalBackupOpen} onClose={() => setGlobalBackupOpen(false)} games={allGames} />
      <GlobalImportDialog open={globalImportOpen} onClose={() => setGlobalImportOpen(false)} />
    </div>
  );
}
