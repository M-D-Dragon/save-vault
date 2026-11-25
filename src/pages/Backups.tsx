import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Archive,
  CheckCircle2,
  CheckSquare,
  ChevronDown,
  ChevronUp,
  Clock,
  Cpu,
  Download,
  FolderArchive,
  FolderInput,
  FolderOpen,
  Gamepad2,
  HardDrive,
  History,
  Pin,
  RefreshCw,
  RotateCcw,
  Search,
  ShieldCheck,
  ShieldPlus,
  Square,
  Trash2,
} from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { errMsg } from "@/lib/utils";
import {
  backupLabel,
  formatBytes,
  formatDateTime,
  timeAgo,
  useI18n,
  type TKey,
} from "@/lib/i18n";
import { useApp } from "@/lib/store";
import { Button } from "@/components/ui/button";
import { Cover } from "@/components/GameCard";
import { GlobalBackupDialog } from "@/components/GlobalBackupDialog";
import { GlobalImportDialog } from "@/components/GlobalImportDialog";
import { BackupsDialog } from "@/components/BackupsDialog";
import { SmartImportDialog } from "@/components/SmartImportDialog";

type Tab = "games" | "all" | "global";

export default function Backups() {
  const { games, scanning, rescan, backupGame, settings } = useApp();
  const { t } = useI18n();

  // Navigation par onglets
  const [tab, setTab] = useState<Tab>("games");

  // Données
  const [allBackups, setAllBackups] = useState<api.BackupInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [backupsDir, setBackupsDir] = useState<string>("");

  // Filtres
  const [search, setSearch] = useState("");
  const [onlyWithBackups, setOnlyWithBackups] = useState(true);
  const [labelFilter, setLabelFilter] = useState<string>("all");

  // États d'expansion par jeu
  const [expandedGames, setExpandedGames] = useState<Set<string>>(new Set());

  // Confirmations
  const [confirmRestoreId, setConfirmRestoreId] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [historyGame, setHistoryGame] = useState<api.DetectedGame | null>(null);

  // Dialogues globaux
  const [globalBackupOpen, setGlobalBackupOpen] = useState(false);
  const [globalImportOpen, setGlobalImportOpen] = useState(false);
  const [smartImportOpen, setSmartImportOpen] = useState(false);

  // Inspecteur d'archive globale in-page
  const [inspectedFile, setInspectedFile] = useState<string | null>(null);
  const [manifest, setManifest] = useState<api.GlobalBackupManifest | null>(null);
  const [selectedGlobalIds, setSelectedGlobalIds] = useState<Set<string>>(new Set());
  const [inspecting, setInspecting] = useState(false);
  const [restoringGlobal, setRestoringGlobal] = useState(false);

  // Chargement initial des backups
  const loadBackups = useCallback(async () => {
    setLoading(true);
    try {
      const [list, dir] = await Promise.all([
        api.listAllBackups(),
        api.getBackupsDir().catch(() => ""),
      ]);
      setAllBackups(list);
      setBackupsDir(dir);
    } catch (e) {
      toast.error(t("backups.readFailed"), { description: errMsg(e) });
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    void loadBackups();
  }, [loadBackups]);

  // Indexation des backups par gameId
  const backupsByGame = useMemo(() => {
    const map = new Map<string, api.BackupInfo[]>();
    for (const b of allBackups) {
      const arr = map.get(b.gameId) ?? [];
      arr.push(b);
      map.set(b.gameId, arr);
    }
    return map;
  }, [allBackups]);

  // Statistiques globales
  const totalBackupsCount = allBackups.length;
  const totalBackupsSize = useMemo(
    () => allBackups.reduce((acc, b) => acc + b.sizeBytes, 0),
    [allBackups]
  );
  const gamesWithBackupsCount = useMemo(() => backupsByGame.size, [backupsByGame]);
  const latestBackup = allBackups[0] ?? null;

  // Jeux enrichis avec leurs backups
  const enrichedGames = useMemo(() => {
    return games.map((g) => {
      const bks = backupsByGame.get(g.id) ?? [];
      const size = bks.reduce((acc, b) => acc + b.sizeBytes, 0);
      const latest = bks[0] ?? null;
      return {
        game: g,
        backups: bks,
        totalSize: size,
        latestBackup: latest,
      };
    });
  }, [games, backupsByGame]);

  // Filtrage des jeux pour l'onglet "Par Jeu"
  const filteredGames = useMemo(() => {
    const q = search.trim().toLowerCase();
    return enrichedGames.filter((entry) => {
      if (onlyWithBackups && entry.backups.length === 0) return false;
      if (!q) return true;
      return (
        entry.game.name.toLowerCase().includes(q) ||
        entry.game.id.toLowerCase().includes(q) ||
        entry.game.savePath.toLowerCase().includes(q)
      );
    });
  }, [enrichedGames, onlyWithBackups, search]);

  // Filtrage des backups pour l'onglet "Tous les Backups"
  const filteredBackups = useMemo(() => {
    const q = search.trim().toLowerCase();
    return allBackups.filter((b) => {
      if (labelFilter !== "all" && b.label !== labelFilter) return false;
      if (!q) return true;
      const gameObj = games.find((g) => g.id === b.gameId);
      const gameName = b.gameName ?? gameObj?.name ?? b.gameId;
      return (
        gameName.toLowerCase().includes(q) ||
        b.label.toLowerCase().includes(q) ||
        b.id.toLowerCase().includes(q)
      );
    });
  }, [allBackups, labelFilter, search, games]);

  // Toggle accordéon pour un jeu
  const toggleExpand = (gameId: string) => {
    setExpandedGames((prev) => {
      const next = new Set(prev);
      if (next.has(gameId)) next.delete(gameId);
      else next.add(gameId);
      return next;
    });
  };

  // Actions de restauration et suppression d'un backup
  const handleRestore = async (b: api.BackupInfo) => {
    const game = games.find((g) => g.id === b.gameId);
    if (!game) {
      toast.error(t("backups.restoreFailed"), {
        description: "Jeu associé introuvable dans la liste actuelle.",
      });
      return;
    }
    try {
      await api.restoreBackup(game, b.id, settings.maxBackups);
      toast.success(t("backupsPage.restoreSuccess"), {
        description: `${game.name} · ${b.id.replace(".zip", "")}`,
      });
      setConfirmRestoreId(null);
      await Promise.all([loadBackups(), rescan()]);
    } catch (e) {
      toast.error(t("backups.restoreFailed"), { description: errMsg(e) });
    }
  };

  const handleDelete = async (b: api.BackupInfo) => {
    try {
      await api.deleteBackup(b.gameId, b.id);
      toast.success(t("backupsPage.deleteBackupSuccess"));
      setConfirmDeleteId(null);
      await Promise.all([loadBackups(), rescan()]);
    } catch (e) {
      toast.error(t("backups.deleteFailed"), { description: errMsg(e) });
    }
  };

  const handleOpenVaultFolder = async () => {
    if (!backupsDir) return;
    try {
      await api.openSaveFolder(backupsDir);
    } catch (e) {
      toast.error("Impossible d'ouvrir le dossier", { description: errMsg(e) });
    }
  };

  const handleTogglePin = async (b: api.BackupInfo) => {
    try {
      const next = await api.togglePinBackup(b.gameId, b.id);
      setAllBackups((prev) =>
        prev.map((it) => (it.gameId === b.gameId && it.id === b.id ? { ...it, pinned: next } : it)),
      );
      toast.success(next ? t("backups.pinnedDone") : t("backups.unpinnedDone"));
    } catch (e) {
      toast.error(t("common.error"), { description: errMsg(e) });
    }
  };

  // Gestion de l'archive globale in-page
  const handlePickAndInspectGlobal = async () => {
    try {
      const p = await api.pickPath("zip");
      if (!p) return;
      setInspecting(true);
      const m = await api.inspectGlobalBackup(p);
      setInspectedFile(p);
      setManifest(m);
      setSelectedGlobalIds(new Set(m.games.map((g) => g.id)));
      toast.success(t("globalImport.title"), {
        description: t("backupsPage.gamesInArchive", { count: m.games.length }),
      });
    } catch (e) {
      toast.error(t("globalImport.failed"), { description: errMsg(e) });
      setInspectedFile(null);
      setManifest(null);
    } finally {
      setInspecting(false);
    }
  };

  const handleToggleGlobalGame = (id: string) => {
    setSelectedGlobalIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const handleSelectAllGlobal = () => {
    if (!manifest) return;
    setSelectedGlobalIds(new Set(manifest.games.map((g) => g.id)));
  };

  const handleDeselectAllGlobal = () => {
    setSelectedGlobalIds(new Set());
  };

  const handleRestoreGlobal = async () => {
    if (!inspectedFile || !manifest) return;
    const selected = Array.from(selectedGlobalIds);
    if (selected.length === 0) {
      toast.info(t("globalImport.noGames"));
      return;
    }

    setRestoringGlobal(true);
    try {
      const report = await api.restoreGlobalBackup(
        inspectedFile,
        selected,
        settings.maxBackups
      );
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
        await Promise.all([loadBackups(), rescan()]);
      }
    } catch (e) {
      toast.error(t("globalImport.failed"), { description: errMsg(e) });
    } finally {
      setRestoringGlobal(false);
    }
  };

  // Badge stylisé selon le label du backup
  const renderLabelBadge = (label: string) => {
    let colorClass = "bg-accent/15 text-accent-soft border-accent/25";
    if (label.includes("suppression")) {
      colorClass = "bg-rose-500/15 text-rose-300 border-rose-500/30";
    } else if (label.includes("edition")) {
      colorClass = "bg-amber-500/15 text-amber-300 border-amber-500/30";
    } else if (label.includes("auto")) {
      colorClass = "bg-emerald-500/15 text-emerald-300 border-emerald-500/30";
    } else if (label.includes("global")) {
      colorClass = "bg-indigo-500/15 text-indigo-300 border-indigo-500/30";
    }

    return (
      <span
        className={`inline-flex items-center rounded-md px-2 py-0.5 text-[11px] font-medium border ${colorClass}`}
      >
        {backupLabel(label)}
      </span>
    );
  };

  return (
    <div className="flex h-full flex-col overflow-hidden pr-2">
      {/* En-tête principal */}
      <header className="mb-5 flex flex-wrap items-center justify-between gap-4">
        <div>
          <div className="flex items-center gap-2">
            <h1 className="font-display text-2xl font-semibold">
              {t("backupsPage.title")}
            </h1>
            <span className="glass inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-xs font-semibold text-accent-soft">
              <Archive size={12} />
              {totalBackupsCount}
            </span>
          </div>
          <p className="text-sm text-fg-muted">{t("backupsPage.subtitle")}</p>
        </div>

        {/* Actions rapides globales */}
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="primary"
            size="sm"
            onClick={() => setSmartImportOpen(true)}
            title={t("smartImport.desc")}
          >
            <Download size={15} />
            {t("smartImport.btn")}
          </Button>

          <Button
            variant="glass"
            size="sm"
            onClick={() => setGlobalBackupOpen(true)}
            title={t("globalBackup.desc")}
          >
            <Archive size={15} className="text-accent-soft" />
            {t("globalBackup.btn")}
          </Button>

          <Button
            variant="glass"
            size="sm"
            onClick={() => setGlobalImportOpen(true)}
            title={t("globalImport.desc")}
          >
            <FolderInput size={15} />
            {t("globalImport.btn")}
          </Button>

          {backupsDir && (
            <Button
              variant="glass"
              size="sm"
              onClick={handleOpenVaultFolder}
              title={backupsDir}
            >
              <FolderOpen size={15} />
              {t("backupsPage.openFolder")}
            </Button>
          )}

          <Button
            variant="glass"
            size="icon"
            onClick={() => {
              void loadBackups();
              void rescan();
            }}
            aria-label={t("backupsPage.refresh")}
            title={t("backupsPage.refresh")}
          >
            <RefreshCw
              size={15}
              className={loading || scanning ? "animate-spin" : ""}
            />
          </Button>
        </div>
      </header>

      {/* Cartes KPI synthétiques */}
      <div className="mb-4 sm:mb-5 grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5 sm:gap-3.5">
        <div className="glass-interactive flex items-center gap-3 rounded-2xl p-3.5">
          <div className="grid h-10 w-10 place-items-center rounded-xl bg-gradient-to-br from-accent/25 to-accent-2/15 border border-accent/20 text-accent-soft shrink-0">
            <Archive size={18} />
          </div>
          <div className="min-w-0">
            <p className="font-display text-lg font-bold leading-tight tabular-nums">
              {totalBackupsCount}
            </p>
            <p className="truncate text-xs text-fg-muted">
              {t("backupsPage.statTotalBackups")}
            </p>
          </div>
        </div>

        <div className="glass-interactive flex items-center gap-3 rounded-2xl p-3.5">
          <div className="grid h-10 w-10 place-items-center rounded-xl bg-gradient-to-br from-accent/25 to-accent-2/15 border border-accent/20 text-accent-soft shrink-0">
            <HardDrive size={18} />
          </div>
          <div className="min-w-0">
            <p className="font-display text-lg font-bold leading-tight tabular-nums">
              {formatBytes(totalBackupsSize)}
            </p>
            <p className="truncate text-xs text-fg-muted">
              {t("backupsPage.statTotalSize")}
            </p>
          </div>
        </div>

        <div className="glass-interactive flex items-center gap-3 rounded-2xl p-3.5">
          <div className="grid h-10 w-10 place-items-center rounded-xl bg-gradient-to-br from-accent/25 to-accent-2/15 border border-accent/20 text-accent-soft shrink-0">
            <ShieldCheck size={18} />
          </div>
          <div className="min-w-0">
            <p className="font-display text-lg font-bold leading-tight tabular-nums">
              {gamesWithBackupsCount} / {games.length}
            </p>
            <p className="truncate text-xs text-fg-muted">
              {t("backupsPage.statProtectedGames")}
            </p>
          </div>
        </div>

        <div className="glass-interactive flex items-center gap-3 rounded-2xl p-3.5">
          <div className="grid h-10 w-10 place-items-center rounded-xl bg-gradient-to-br from-accent/25 to-accent-2/15 border border-accent/20 text-accent-soft shrink-0">
            <Clock size={18} />
          </div>
          <div className="min-w-0">
            <p className="truncate font-display text-sm font-semibold leading-tight">
              {latestBackup ? timeAgo(latestBackup.createdAt) : t("common.never")}
            </p>
            <p className="truncate text-xs text-fg-muted">
              {latestBackup?.gameName ?? t("backupsPage.statLatestBackup")}
            </p>
          </div>
        </div>
      </div>

      {/* Barre de navigation des onglets & Barre de recherche */}
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3 border-b border-ink/10 pb-3">
        <div className="flex items-center gap-1.5 rounded-xl border border-ink/10 bg-well p-1">
          <button
            type="button"
            onClick={() => setTab("games")}
            className={`flex items-center gap-2 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors ${
              tab === "games"
                ? "bg-accent/20 text-fg shadow-sm"
                : "text-fg-muted hover:text-fg"
            }`}
          >
            <Gamepad2 size={14} className={tab === "games" ? "text-accent-soft" : ""} />
            <span>{t("backupsPage.tabGames")}</span>
            <span className="rounded-full bg-ink/10 px-1.5 py-0.2 text-[10px]">
              {filteredGames.length}
            </span>
          </button>

          <button
            type="button"
            onClick={() => setTab("all")}
            className={`flex items-center gap-2 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors ${
              tab === "all"
                ? "bg-accent/20 text-fg shadow-sm"
                : "text-fg-muted hover:text-fg"
            }`}
          >
            <History size={14} className={tab === "all" ? "text-accent-soft" : ""} />
            <span>{t("backupsPage.tabAll")}</span>
            <span className="rounded-full bg-ink/10 px-1.5 py-0.2 text-[10px]">
              {allBackups.length}
            </span>
          </button>

          <button
            type="button"
            onClick={() => setTab("global")}
            className={`flex items-center gap-2 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors ${
              tab === "global"
                ? "bg-accent/20 text-fg shadow-sm"
                : "text-fg-muted hover:text-fg"
            }`}
          >
            <FolderArchive
              size={14}
              className={tab === "global" ? "text-accent-soft" : ""}
            />
            <span>{t("backupsPage.tabGlobal")}</span>
            {manifest && (
              <span className="rounded-full bg-accent/20 px-1.5 py-0.2 text-[10px] text-accent-soft">
                {manifest.games.length}
              </span>
            )}
          </button>
        </div>

        {/* Filtres contextuels selon l'onglet actif */}
        {tab !== "global" && (
          <div className="flex flex-wrap items-center gap-2">
            <div className="relative">
              <Search
                size={14}
                className="absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-faint"
              />
              <input
                className="field-input h-8 w-48 pl-8 text-xs sm:w-64"
                placeholder={t("backupsPage.searchPlaceholder")}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>

            {tab === "games" && (
              <Button
                variant={onlyWithBackups ? "primary" : "glass"}
                size="sm"
                onClick={() => setOnlyWithBackups((v) => !v)}
                className="h-8 text-xs"
              >
                {onlyWithBackups
                  ? t("backupsPage.filterOnlyWithBackups")
                  : t("backupsPage.filterAllGames")}
              </Button>
            )}

            {tab === "all" && (
              <select
                className="field-input h-8 py-0 text-xs"
                value={labelFilter}
                onChange={(e) => setLabelFilter(e.target.value)}
              >
                <option value="all">Toutes les étiquettes</option>
                <option value="manuel">Manuel</option>
                <option value="auto">Automatique</option>
                <option value="avant-edition">Avant édition</option>
                <option value="avant-suppression">Avant suppression</option>
                <option value="avant-import-global">Avant import global</option>
              </select>
            )}
          </div>
        )}
      </div>

      {/* Contenu principal scrollable */}
      <div className="-mr-2 flex-1 overflow-y-auto pr-2 pb-6">
        {/* ONGLET 1 : PAR JEU */}
        {tab === "games" && (
          <div className="space-y-3">
            {filteredGames.length === 0 ? (
              <div className="glass mx-auto mt-12 max-w-md rounded-2xl p-8 text-center">
                <Archive size={32} className="mx-auto text-fg-faint mb-3" />
                <p className="font-display text-base font-semibold">
                  {t("backupsPage.noBackupsFound")}
                </p>
                <p className="mt-1 text-xs text-fg-muted">
                  {t("backupsPage.noBackupsFoundDesc")}
                </p>
              </div>
            ) : (
              filteredGames.map(({ game, backups, totalSize, latestBackup: latest }) => {
                const isExpanded = expandedGames.has(game.id);
                return (
                  <div
                    key={game.id}
                    className="glass rounded-xl border border-ink/10 transition-all overflow-hidden"
                  >
                    {/* Ligne principale du jeu */}
                    <div className="flex flex-wrap items-center gap-3 p-3.5">
                      <Cover
                        name={game.name}
                        steamAppId={game.steamAppId}
                        engine={game.engine}
                        className="h-12 w-12 shrink-0 rounded-lg"
                      />

                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <h3 className="truncate font-display text-sm font-semibold text-fg">
                            {game.name}
                          </h3>
                          <span className="inline-flex items-center gap-1 rounded bg-well px-1.5 py-0.2 text-[10px] font-medium text-fg-muted border border-ink/10">
                            <Gamepad2 size={10} className="text-accent-soft" />
                            {t(`launcher.${game.launcher}` as TKey)}
                          </span>
                          <span className="inline-flex items-center gap-1 rounded bg-accent/10 px-1.5 py-0.2 text-[10px] font-medium text-accent-soft border border-accent/20">
                            <Cpu size={10} />
                            {t(`engine.${game.engine}` as TKey)}
                          </span>
                          {game.missing && (
                            <span className="inline-flex items-center rounded bg-amber-500/15 px-1.5 py-0.2 text-[10px] font-medium text-amber-400 border border-amber-500/30">
                              {t("card.missing")}
                            </span>
                          )}
                        </div>

                        <div className="mt-1 flex flex-wrap items-center gap-3 text-xs text-fg-muted">
                          <span className="font-medium text-fg">
                            {t("backupsPage.backupsCount", { count: backups.length })}
                          </span>
                          <span>•</span>
                          <span>{formatBytes(totalSize)}</span>
                          {latest && (
                            <>
                              <span>•</span>
                              <span>
                                Dernier : {timeAgo(latest.createdAt)} (
                                {backupLabel(latest.label)})
                              </span>
                            </>
                          )}
                        </div>
                      </div>

                      {/* Actions sur le jeu */}
                      <div className="flex items-center gap-2">
                        <Button
                          variant="glass"
                          size="sm"
                          onClick={() => void backupGame(game)}
                          disabled={game.missing}
                          title={game.missing ? t("card.backupMissing") : t("dash.makeBackup")}
                        >
                          <ShieldPlus size={14} className="text-accent-soft" />
                          <span className="hidden sm:inline">{t("common.backup")}</span>
                        </Button>

                        <Button
                          variant="ghost"
                          size="sm"
                          onClick={() => setHistoryGame(game)}
                          title={t("card.history")}
                        >
                          <History size={14} />
                          <span className="hidden sm:inline">{t("backupsPage.viewHistory")}</span>
                        </Button>

                        <Button
                          variant="ghost"
                          size="icon"
                          onClick={() => toggleExpand(game.id)}
                          aria-label={isExpanded ? "Replier" : "Déplier"}
                        >
                          {isExpanded ? <ChevronUp size={16} /> : <ChevronDown size={16} />}
                        </Button>
                      </div>
                    </div>

                    {/* Section accordéon déroulante contenant la liste détaillée des backups */}
                    {isExpanded && (
                      <div className="border-t border-ink/10 bg-well/40 p-3">
                        {backups.length === 0 ? (
                          <p className="py-3 text-center text-xs text-fg-muted">
                            {t("backups.empty")}
                          </p>
                        ) : (
                          <div className="space-y-2">
                            {backups.map((b) => (
                              <div
                                key={b.id}
                                className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-ink/10 bg-well/80 px-3 py-2 text-xs transition-colors"
                              >
                                <div className="min-w-0 flex-1">
                                  <div className="flex flex-wrap items-center gap-2">
                                    <span className="font-mono text-xs font-semibold text-fg">
                                      {formatDateTime(b.createdAt)}
                                    </span>
                                    {renderLabelBadge(b.label)}
                                    {b.pinned && (
                                      <span className="inline-flex items-center gap-1 rounded-md border border-amber-500/35 bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-amber-600 dark:text-amber-300">
                                        <Pin size={10} /> {t("backups.pinned")}
                                      </span>
                                    )}
                                    <span className="text-fg-muted">•</span>
                                    <span className="text-fg-muted">
                                      {formatBytes(b.sizeBytes)}
                                    </span>
                                  </div>
                                  <p className="truncate font-mono text-[11px] text-fg-muted mt-0.5" title={b.id}>
                                    {b.id}
                                  </p>
                                </div>

                                <div className="flex items-center gap-2">
                                  <Button
                                    variant="ghost"
                                    size="icon"
                                    onClick={() => void handleTogglePin(b)}
                                    aria-label={b.pinned ? t("backups.unpin") : t("backups.pin")}
                                    title={b.pinned ? t("backups.unpin") : t("backups.pin")}
                                    className={`h-7 w-7 ${b.pinned ? "text-amber-500 hover:text-amber-400" : "text-fg-muted hover:text-fg"}`}
                                  >
                                    <Pin size={13} className={b.pinned ? "fill-amber-400/40" : ""} />
                                  </Button>
                                  {confirmRestoreId === b.id ? (
                                    <>
                                      <Button
                                        variant="primary"
                                        size="sm"
                                        onClick={() => void handleRestore(b)}
                                        className="h-7 text-xs"
                                      >
                                        {t("common.confirm")}
                                      </Button>
                                      <Button
                                        variant="ghost"
                                        size="sm"
                                        onClick={() => setConfirmRestoreId(null)}
                                        className="h-7 text-xs"
                                      >
                                        {t("common.cancel")}
                                      </Button>
                                    </>
                                  ) : (
                                    <Button
                                      variant="glass"
                                      size="sm"
                                      onClick={() => setConfirmRestoreId(b.id)}
                                      className="h-7 text-xs"
                                    >
                                      <RotateCcw size={12} />
                                      <span>{t("backups.restore")}</span>
                                    </Button>
                                  )}

                                  {confirmDeleteId === b.id ? (
                                    <>
                                      <Button
                                        variant="danger"
                                        size="sm"
                                        onClick={() => void handleDelete(b)}
                                        className="h-7 text-xs"
                                      >
                                        {t("common.confirm")}
                                      </Button>
                                      <Button
                                        variant="ghost"
                                        size="sm"
                                        onClick={() => setConfirmDeleteId(null)}
                                        className="h-7 text-xs"
                                      >
                                        {t("common.cancel")}
                                      </Button>
                                    </>
                                  ) : (
                                    <Button
                                      variant="ghost"
                                      size="icon"
                                      onClick={() => setConfirmDeleteId(b.id)}
                                      aria-label={t("backups.delete")}
                                      className="h-7 w-7 text-fg-muted hover:text-rose-400"
                                    >
                                      <Trash2 size={13} />
                                    </Button>
                                  )}
                                </div>
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        )}

        {/* ONGLET 2 : TOUS LES BACKUPS (TIMELINE CHRONOLOGIQUE) */}
        {tab === "all" && (
          <div className="space-y-2">
            {filteredBackups.length === 0 ? (
              <div className="glass mx-auto mt-12 max-w-md rounded-2xl p-8 text-center">
                <Archive size={32} className="mx-auto text-fg-faint mb-3" />
                <p className="font-display text-base font-semibold">
                  {t("backupsPage.noBackupsFound")}
                </p>
                <p className="mt-1 text-xs text-fg-muted">
                  {t("backupsPage.noBackupsFoundDesc")}
                </p>
              </div>
            ) : (
              filteredBackups.map((b) => {
                const game = games.find((g) => g.id === b.gameId);
                const gameName = b.gameName ?? game?.name ?? b.gameId;

                return (
                  <div
                    key={`${b.gameId}-${b.id}`}
                    className="glass flex flex-wrap items-center justify-between gap-3 rounded-xl p-3 border border-ink/10 transition-colors"
                  >
                    <div className="flex items-center gap-3 min-w-0 flex-1">
                      {game && (
                        <Cover
                          name={game.name}
                          steamAppId={game.steamAppId}
                          engine={game.engine}
                          className="h-10 w-10 shrink-0 rounded-lg"
                        />
                      )}
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-display text-sm font-semibold text-fg">
                            {gameName}
                          </span>
                          {renderLabelBadge(b.label)}
                          {b.pinned && (
                            <span className="inline-flex items-center gap-1 rounded-md border border-amber-500/35 bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-amber-600 dark:text-amber-300">
                              <Pin size={10} /> {t("backups.pinned")}
                            </span>
                          )}
                          <span className="text-xs text-fg-muted">
                            • {formatDateTime(b.createdAt)} ({timeAgo(b.createdAt)})
                          </span>
                        </div>
                        <div className="mt-0.5 flex items-center gap-2 text-xs text-fg-muted font-mono">
                          <span>{formatBytes(b.sizeBytes)}</span>
                          <span>•</span>
                          <span className="truncate" title={b.id}>{b.id}</span>
                        </div>
                      </div>
                    </div>

                    <div className="flex items-center gap-2">
                      <Button
                        variant="ghost"
                        size="icon"
                        onClick={() => void handleTogglePin(b)}
                        aria-label={b.pinned ? t("backups.unpin") : t("backups.pin")}
                        title={b.pinned ? t("backups.unpin") : t("backups.pin")}
                        className={`h-8 w-8 ${b.pinned ? "text-amber-500 hover:text-amber-400" : "text-fg-muted hover:text-fg"}`}
                      >
                        <Pin size={14} className={b.pinned ? "fill-amber-400/40" : ""} />
                      </Button>
                      {confirmRestoreId === b.id ? (
                        <>
                          <Button
                            variant="primary"
                            size="sm"
                            onClick={() => void handleRestore(b)}
                            className="h-8 text-xs"
                          >
                            {t("common.confirm")}
                          </Button>
                          <Button
                            variant="ghost"
                            size="sm"
                            onClick={() => setConfirmRestoreId(null)}
                            className="h-8 text-xs"
                          >
                            {t("common.cancel")}
                          </Button>
                        </>
                      ) : (
                        <Button
                          variant="glass"
                          size="sm"
                          onClick={() => setConfirmRestoreId(b.id)}
                          className="h-8 text-xs"
                        >
                          <RotateCcw size={13} />
                          <span>{t("backups.restore")}</span>
                        </Button>
                      )}

                      {confirmDeleteId === b.id ? (
                        <>
                          <Button
                            variant="danger"
                            size="sm"
                            onClick={() => void handleDelete(b)}
                            className="h-8 text-xs"
                          >
                            {t("common.confirm")}
                          </Button>
                          <Button
                            variant="ghost"
                            size="sm"
                            onClick={() => setConfirmDeleteId(null)}
                            className="h-8 text-xs"
                          >
                            {t("common.cancel")}
                          </Button>
                        </>
                      ) : (
                        <Button
                          variant="ghost"
                          size="icon"
                          onClick={() => setConfirmDeleteId(b.id)}
                          aria-label={t("backups.delete")}
                          className="h-8 w-8 text-fg-muted hover:text-rose-400"
                        >
                          <Trash2 size={14} />
                        </Button>
                      )}
                    </div>
                  </div>
                );
              })
            )}
          </div>
        )}

        {/* ONGLET 3 : ARCHIVE GLOBALE (HUB & INSPECTEUR INTERACTIF) */}
        {tab === "global" && (
          <div className="space-y-4">
            {/* Carte d'action et d'explication globale */}
            <div className="glass rounded-2xl p-5 border border-ink/10">
              <div className="flex flex-wrap items-center justify-between gap-4">
                <div className="max-w-2xl">
                  <div className="flex items-center gap-2">
                    <Archive size={18} className="text-accent-soft" />
                    <h2 className="font-display text-lg font-bold text-fg">
                      {t("backupsPage.globalTitle")}
                    </h2>
                  </div>
                  <p className="mt-1.5 text-xs text-fg-muted leading-relaxed">
                    {t("backupsPage.globalDesc")}
                  </p>
                </div>

                <div className="flex flex-wrap items-center gap-2.5">
                  <Button
                    variant="primary"
                    size="sm"
                    onClick={() => setGlobalBackupOpen(true)}
                  >
                    <Archive size={15} />
                    <span>{t("backupsPage.createGlobalBtn")}</span>
                  </Button>

                  <Button
                    variant="glass"
                    size="sm"
                    onClick={handlePickAndInspectGlobal}
                    disabled={inspecting}
                  >
                    <FolderInput size={15} />
                    <span>{t("backupsPage.inspectArchiveBtn")}</span>
                  </Button>
                </div>
              </div>
            </div>

            {/* Vue de l'archive inspectée */}
            {manifest && inspectedFile ? (
              <div className="glass rounded-2xl border border-ink/10 p-5 space-y-4">
                <div className="flex flex-wrap items-center justify-between gap-3 border-b border-ink/10 pb-3">
                  <div>
                    <div className="flex items-center gap-2">
                      <FolderArchive size={18} className="text-accent-soft" />
                      <h3 className="font-display text-base font-semibold text-fg">
                        {t("backupsPage.archiveDetails")}
                      </h3>
                      <span className="glass rounded-full px-2 py-0.5 text-xs text-accent-soft font-mono">
                        v{manifest.appVersion}
                      </span>
                    </div>
                    <p className="truncate font-mono text-xs text-fg-muted mt-1" title={inspectedFile}>
                      {inspectedFile}
                    </p>
                  </div>

                  <div className="flex items-center gap-4 text-xs text-fg-muted">
                    <span>
                      <strong className="text-fg font-semibold">{manifest.totalGames}</strong>{" "}
                      jeux inclus
                    </span>
                    <span>•</span>
                    <span>
                      Taille globale :{" "}
                      <strong className="text-fg font-semibold">
                        {formatBytes(manifest.totalSizeBytes)}
                      </strong>
                    </span>
                    <span>•</span>
                    <span>Créé {timeAgo(manifest.createdAt)}</span>
                  </div>
                </div>

                {/* Contrôles de sélection de masse */}
                <div className="flex items-center justify-between text-xs">
                  <span className="font-medium text-fg">
                    {selectedGlobalIds.size} sur {manifest.games.length} sélectionnés
                  </span>
                  <div className="flex items-center gap-3">
                    <button
                      type="button"
                      onClick={handleSelectAllGlobal}
                      className="flex items-center gap-1 text-fg-muted hover:text-accent-soft transition-colors"
                    >
                      <CheckSquare size={13} />
                      <span>{t("globalBackup.selectAll")}</span>
                    </button>
                    <span className="text-fg-faint">•</span>
                    <button
                      type="button"
                      onClick={handleDeselectAllGlobal}
                      className="flex items-center gap-1 text-fg-muted hover:text-accent-soft transition-colors"
                    >
                      <Square size={13} />
                      <span>{t("globalBackup.deselectAll")}</span>
                    </button>
                  </div>
                </div>

                {/* Liste des jeux contenus dans l'archive globale */}
                <div className="max-h-[46vh] space-y-2 overflow-y-auto pr-1">
                  {manifest.games.map((g) => {
                    const isSelected = selectedGlobalIds.has(g.id);
                    return (
                      <div
                        key={g.id}
                        onClick={() => handleToggleGlobalGame(g.id)}
                        className={`flex items-start gap-3 rounded-xl border p-3 cursor-pointer transition-colors ${
                          isSelected
                            ? "border-accent/40 bg-accent/10"
                            : "border-ink/10 bg-well/50 opacity-70 hover:opacity-100"
                        }`}
                      >
                        <button
                          type="button"
                          className="mt-0.5 text-accent-soft"
                          aria-label={isSelected ? "Désélectionner" : "Sélectionner"}
                        >
                          {isSelected ? <CheckSquare size={16} /> : <Square size={16} />}
                        </button>

                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="font-display text-sm font-semibold text-fg">
                              {g.name}
                            </span>
                            <span className="inline-flex items-center gap-1 rounded bg-well px-1.5 py-0.2 text-[10px] font-medium text-fg-muted border border-ink/10">
                              <Gamepad2 size={10} className="text-accent-soft" />
                              {t(`launcher.${g.launcher}` as TKey)}
                            </span>
                            <span className="inline-flex items-center gap-1 rounded bg-accent/10 px-1.5 py-0.2 text-[10px] font-medium text-accent-soft border border-accent/20">
                              <Cpu size={10} />
                              {t(`engine.${g.engine}` as TKey)}
                            </span>
                            {g.alreadyExists ? (
                              <span className="inline-flex items-center gap-1 rounded bg-amber-500/15 px-1.5 py-0.2 text-[10px] font-medium text-amber-300 border border-amber-500/30">
                                {t("backupsPage.alreadyExists")}
                              </span>
                            ) : (
                              <span className="inline-flex items-center gap-1 rounded bg-emerald-500/15 px-1.5 py-0.2 text-[10px] font-medium text-emerald-300 border border-emerald-500/30">
                                {t("backupsPage.newTarget")}
                              </span>
                            )}
                          </div>

                          <div className="mt-1.5 font-mono text-[11px] text-fg-muted">
                            <p className="truncate" title={g.resolvedTargetPath ?? g.originalPath}>
                              <span className="text-fg-faint">Cible :</span>{" "}
                              {g.resolvedTargetPath ?? g.originalPath}
                            </p>
                          </div>

                          <div className="mt-1 flex items-center gap-3 text-xs text-fg-faint">
                            <span>{g.fileCount} fichiers</span>
                            <span>•</span>
                            <span>{formatBytes(g.sizeBytes)}</span>
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>

                {/* Footer d'action de restauration globale */}
                <div className="flex flex-wrap items-center justify-between gap-3 border-t border-ink/10 pt-3">
                  <div className="flex items-center gap-2 text-xs text-fg-muted">
                    <CheckCircle2 size={15} className="text-accent-soft" />
                    <span>
                      Sauvegarde de sécurité automatique (« avant-import-global ») effectuée avant écriture.
                    </span>
                  </div>

                  <Button
                    variant="primary"
                    onClick={handleRestoreGlobal}
                    disabled={selectedGlobalIds.size === 0 || restoringGlobal}
                  >
                    {restoringGlobal ? (
                      <>
                        <RefreshCw size={15} className="animate-spin" />
                        <span>Restauration en cours…</span>
                      </>
                    ) : (
                      <>
                        <RotateCcw size={15} />
                        <span>{t("backupsPage.restoreSelected")}</span>
                      </>
                    )}
                  </Button>
                </div>
              </div>
            ) : (
              <div className="glass flex flex-col items-center justify-center rounded-2xl p-10 text-center border border-dashed border-ink/15">
                <div className="grid h-12 w-12 place-items-center rounded-2xl bg-accent/10 text-accent-soft mb-3">
                  <FolderArchive size={24} />
                </div>
                <h3 className="font-display text-base font-semibold text-fg">
                  {t("backupsPage.noArchiveLoaded")}
                </h3>
                <p className="mt-1.5 max-w-md text-xs text-fg-muted leading-relaxed">
                  {t("backupsPage.noArchiveLoadedDesc")}
                </p>
                <div className="mt-5 flex items-center gap-3">
                  <Button variant="primary" onClick={handlePickAndInspectGlobal}>
                    <FolderInput size={15} />
                    <span>{t("backupsPage.inspectArchiveBtn")}</span>
                  </Button>
                  <Button variant="glass" onClick={() => setGlobalBackupOpen(true)}>
                    <Archive size={15} />
                    <span>{t("backupsPage.createGlobalBtn")}</span>
                  </Button>
                </div>
              </div>
            )}
          </div>
        )}
      </div>

      {/* Dialogues modulaires */}
      <GlobalBackupDialog
        open={globalBackupOpen}
        onClose={() => setGlobalBackupOpen(false)}
        games={games}
      />
      <GlobalImportDialog
        open={globalImportOpen}
        onClose={() => {
          setGlobalImportOpen(false);
          void loadBackups();
        }}
      />
      <BackupsDialog
        game={historyGame}
        onClose={() => {
          setHistoryGame(null);
          void loadBackups();
        }}
      />
      <SmartImportDialog
        open={smartImportOpen}
        onOpenChange={(o) => {
          setSmartImportOpen(o);
          if (!o) void loadBackups();
        }}
      />
    </div>
  );
}
