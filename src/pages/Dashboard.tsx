import { useMemo, useState } from "react";
import { motion } from "framer-motion";
import {
  Archive,
  ArrowRight,
  Cpu,
  FileCog,
  FolderInput,
  Gamepad2,
  HardDrive,
  KeyRound,
  Library,
  ShieldPlus,
  Sparkles,
} from "lucide-react";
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

  const engineBreakdown = useMemo(() => {
    const counts = new Map<string, number>();
    for (const g of games) {
      const eng = g.engine || "custom";
      counts.set(eng, (counts.get(eng) ?? 0) + 1);
    }
    return [...counts.entries()].sort((a, b) => b[1] - a[1]).slice(0, 6);
  }, [games]);

  const stats = [
    { icon: Library, label: t("dash.statGames"), value: String(games.length) },
    { icon: HardDrive, label: t("dash.statSize"), value: formatBytes(totalSize) },
    { icon: FileCog, label: t("dash.statEditable"), value: String(editable) },
  ];

  return (
    <div className="h-full overflow-y-auto pr-2 pb-6">
      <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="font-display text-2xl font-bold tracking-tight">{t("dash.title")}</h1>
          <p className="text-sm text-fg-muted">
            {scanning ? t("dash.subtitleScanning") : t("dash.subtitle")}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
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
        <motion.section
          initial={{ opacity: 0, y: 12 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.35, ease: [0.22, 1, 0.36, 1] }}
          className="glass relative overflow-hidden rounded-3xl p-5 sm:p-7"
        >
          {/* Ambient atmospheric bleed behind glass */}
          <div aria-hidden="true" className="pointer-events-none absolute inset-0 overflow-hidden opacity-20 dark:opacity-25">
            <Cover
              name={last.name}
              steamAppId={last.steamAppId}
              engine={last.engine}
              className="h-full w-full scale-110 blur-3xl"
            />
            <div className="absolute inset-0 bg-gradient-to-r from-surface via-surface/80 to-surface/40" />
          </div>

          <div className="relative flex flex-col-reverse md:flex-row items-center justify-between gap-6">
            <div className="min-w-0 flex-1 w-full">
              <div className="flex flex-wrap items-center gap-2">
                <span className="glass inline-flex items-center gap-1.5 rounded-full px-3 py-1 text-xs font-medium text-accent-soft">
                  <Sparkles size={12} />
                  {t("dash.lastPlayed", { when: timeAgo(last.lastModified) })}
                </span>
                <span className="inline-flex items-center gap-1 rounded-full bg-well px-2.5 py-0.5 text-xs font-medium text-fg-muted border border-ink/10">
                  <Gamepad2 size={11} className="text-accent-soft" />
                  {t(`launcher.${last.launcher}` as TKey)}
                </span>
                <span className="inline-flex items-center gap-1 rounded-full bg-accent/15 px-2.5 py-0.5 text-xs font-medium text-accent-soft border border-accent/25">
                  <Cpu size={11} />
                  {t(`engine.${last.engine}` as TKey)}
                </span>
              </div>
              <h2 className="mt-3 truncate font-display text-2xl sm:text-3xl font-bold tracking-tight text-fg" title={last.name}>
                {last.name}
              </h2>
              <p className="mt-1.5 truncate text-xs text-fg-muted font-mono" title={last.savePath}>
                {last.savePath}
              </p>
              <div className="mt-5 flex flex-wrap items-center gap-3">
                <Button variant="primary" size="sm" onClick={() => void backupGame(last)}>
                  <ShieldPlus size={15} /> {t("dash.makeBackup")}
                </Button>
                <Button variant="glass" size="sm" disabled={last.editableCount === 0} onClick={() => openEditor(last.id)}>
                  {t("dash.openEditor")}
                </Button>
              </div>
            </div>

            {/* Miniature 16:9 avec élévation spatiale et bordure spéculaire */}
            <div className="relative aspect-[16/9] w-full max-w-[280px] sm:max-w-[320px] shrink-0 overflow-hidden rounded-2xl border border-ink/15 shadow-glow group">
              <Cover
                name={last.name}
                steamAppId={last.steamAppId}
                engine={last.engine}
                className="h-full w-full transition-transform duration-500 group-hover:scale-105"
              />
              <div className="pointer-events-none absolute inset-0 rounded-2xl ring-1 ring-inset ring-ink/10" />
            </div>
          </div>
        </motion.section>
      ) : (
        <section className="glass rounded-3xl p-10 text-center">
          <p className="font-display text-xl font-semibold">{t("dash.emptyTitle")}</p>
          <p className="mx-auto mt-2 max-w-md text-sm text-fg-muted">
            {t("dash.emptyBody")}
          </p>
          <Button variant="primary" className="mt-5" onClick={() => setPage("games")}>{t("dash.goGames")}</Button>
        </section>
      )}

      {/* Bento KPIs */}
      <div className="mt-4 sm:mt-5 grid grid-cols-1 sm:grid-cols-3 gap-3 sm:gap-4">
        {stats.map(({ icon: Icon, label, value }, i) => (
          <motion.div
            key={label}
            initial={{ opacity: 0, y: 10 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ delay: 0.06 * (i + 1), duration: 0.3 }}
            className="glass-interactive flex items-center gap-3.5 sm:gap-4 rounded-2xl p-4"
          >
            <div className="grid h-11 w-11 place-items-center rounded-xl bg-gradient-to-br from-accent/25 to-accent-2/15 text-accent-soft border border-accent/20 shrink-0">
              <Icon size={20} />
            </div>
            <div className="min-w-0">
              <p className="font-display text-xl font-bold leading-tight tabular-nums">{value}</p>
              <p className="text-xs text-fg-muted truncate mt-0.5">{label}</p>
            </div>
          </motion.div>
        ))}
      </div>

      {/* Bento Row: Engine Telemetry + Universal Crypto Decrypt Studio */}
      <div className="mt-4 sm:mt-5 grid grid-cols-1 lg:grid-cols-5 gap-3 sm:gap-4">
        <div className="glass rounded-2xl p-4 sm:p-5 lg:col-span-3 flex flex-col justify-between">
          <div className="flex items-center justify-between gap-2 mb-3">
            <div className="flex items-center gap-2">
              <Cpu size={16} className="text-accent-soft" />
              <h2 className="font-display text-sm font-semibold">{t("dash.enginesTitle")}</h2>
            </div>
            <span className="text-xs text-fg-faint">{t("dash.enginesHint")}</span>
          </div>
          {engineBreakdown.length > 0 ? (
            <div className="flex flex-wrap gap-2">
              {engineBreakdown.map(([eng, count]) => (
                <button
                  key={eng}
                  type="button"
                  onClick={() => setPage("games")}
                  className="inline-flex items-center gap-2 rounded-xl border border-ink/10 bg-well px-3 py-1.5 text-xs font-medium text-fg-soft transition-colors hover:border-accent/40 hover:text-fg cursor-pointer"
                >
                  <span className="h-1.5 w-1.5 rounded-full bg-accent-soft" />
                  <span>{t(`engine.${eng}` as TKey)}</span>
                  <span className="rounded-md bg-ink/10 px-1.5 py-0.5 text-[10px] font-semibold tabular-nums text-fg-muted">
                    {count}
                  </span>
                </button>
              ))}
            </div>
          ) : (
            <p className="text-xs text-fg-muted">{t("dash.enginesEmpty")}</p>
          )}
        </div>

        <div className="glass-interactive rounded-2xl p-4 sm:p-5 lg:col-span-2 flex flex-col justify-between relative overflow-hidden">
          <div aria-hidden="true" className="pointer-events-none absolute -right-8 -top-8 h-28 w-28 rounded-full bg-accent/15 blur-2xl" />
          <div>
            <div className="flex items-center gap-2 text-accent-soft">
              <KeyRound size={16} />
              <h2 className="font-display text-sm font-semibold text-fg">{t("dash.cryptoTitle")}</h2>
            </div>
            <p className="mt-1.5 text-xs text-fg-muted leading-relaxed">
              {t("dash.cryptoDesc")}
            </p>
          </div>
          <div className="mt-4 flex items-center justify-end">
            <Button variant="primary" size="sm" onClick={() => openEditor(last?.id ?? null)}>
              <KeyRound size={14} />
              {t("dash.cryptoBtn")}
            </Button>
          </div>
        </div>
      </div>

      {recent.length > 1 && (
        <section className="mt-6">
          <div className="mb-3 flex items-center justify-between">
            <h2 className="font-display text-lg font-semibold">{t("dash.recent")}</h2>
            <Button variant="ghost" size="sm" onClick={() => setPage("games")}>
              {t("dash.seeAll")} <ArrowRight size={14} />
            </Button>
          </div>
          <div className="glass divide-y divide-ink/5 rounded-2xl overflow-hidden">
            {recent.slice(1, 6).map((g) => (
              <div key={g.id} className="flex items-center gap-4 px-4 py-3 transition-colors hover:bg-ink/[0.03]">
                <Cover name={g.name} steamAppId={g.steamAppId} engine={g.engine} className="h-10 w-10 shrink-0 rounded-lg [&_span]:text-sm" />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2 flex-wrap">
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
