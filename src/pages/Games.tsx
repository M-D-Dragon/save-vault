import { useMemo, useState, useCallback, useEffect } from "react";
import {
  Archive,
  Columns2,
  Columns3,
  Columns4,
  Download,
  Filter,
  FolderInput,
  FolderPlus,
  List,
  RefreshCw,
  RotateCcw,
  Search,
  X,
} from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { useApp } from "@/lib/store";
import { errMsg } from "@/lib/utils";
import { useI18n, type TKey } from "@/lib/i18n";
import { Button } from "@/components/ui/button";
import { GameCard } from "@/components/GameCard";
import { BackupsDialog } from "@/components/BackupsDialog";
import { ImportDialog } from "@/components/ImportDialog";
import { DeleteSaveDialog } from "@/components/DeleteSaveDialog";
import { GlobalBackupDialog } from "@/components/GlobalBackupDialog";
import { GlobalImportDialog } from "@/components/GlobalImportDialog";
import { SmartImportDialog } from "@/components/SmartImportDialog";

type SortOption = "nameAsc" | "nameDesc" | "dateDesc" | "sizeDesc" | "filesDesc";
type StatusFilter = "all" | "favorites" | "editable" | "missing" | "custom" | "known" | "heuristic";
type ViewMode = "2" | "3" | "4" | "list";

export default function Games() {
  const { games, scanning, rescan, backupGame, openEditor, settings, updateSettings } = useApp();
  const { t } = useI18n();

  // Recherche textuelle avec debounce
  const [rawQuery, setRawQuery] = useState("");
  const [query, setQuery] = useState("");

  // Mode d'affichage des cartes (2 colonnes, 3 colonnes [défaut], 4 colonnes, liste)
  const [viewMode, setViewMode] = useState<ViewMode>(() => {
    try {
      const saved = localStorage.getItem("savevault.games_view_mode");
      if (saved === "2" || saved === "3" || saved === "4" || saved === "list") {
        return saved;
      }
    } catch {}
    return "3";
  });

  const handleViewModeChange = useCallback((mode: ViewMode) => {
    setViewMode(mode);
    try {
      localStorage.setItem("savevault.games_view_mode", mode);
    } catch {}
  }, []);

  // Filtres
  const [launcherFilter, setLauncherFilter] = useState<string>("all");
  const [engineFilter, setEngineFilter] = useState<string>("all");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("all");
  const [sortBy, setSortBy] = useState<SortOption>("nameAsc");

  // Dialogues
  const [importing, setImporting] = useState<api.DetectedGame | null>(null);
  const [history, setHistory] = useState<api.DetectedGame | null>(null);
  const [deleting, setDeleting] = useState<api.DetectedGame | null>(null);
  const [globalBackupOpen, setGlobalBackupOpen] = useState(false);
  const [globalImportOpen, setGlobalImportOpen] = useState(false);
  const [smartImportOpen, setSmartImportOpen] = useState(false);

  useEffect(() => {
    const timer = setTimeout(() => setQuery(rawQuery), 150);
    return () => clearTimeout(timer);
  }, [rawQuery]);

  const handleBackup = useCallback(async (game: api.DetectedGame) => {
    await backupGame(game);
  }, [backupGame]);

  const handleEdit = useCallback((game: api.DetectedGame) => openEditor(game.id), [openEditor]);

  // Listes dynamiques des launchers et moteurs disponibles avec leurs compteurs
  const launcherCounts = useMemo(() => {
    const map = new Map<string, number>();
    for (const g of games) {
      const l = g.launcher || "other";
      map.set(l, (map.get(l) ?? 0) + 1);
    }
    return map;
  }, [games]);

  const engineCounts = useMemo(() => {
    const map = new Map<string, number>();
    for (const g of games) {
      const e = g.engine || "custom";
      map.set(e, (map.get(e) ?? 0) + 1);
    }
    return map;
  }, [games]);

  const statusCounts = useMemo(() => {
    const favSet = new Set(settings.favoriteGameIds ?? []);
    return {
      favorites: games.filter((g) => favSet.has(g.id)).length,
      editable: games.filter((g) => g.editableCount > 0).length,
      missing: games.filter((g) => g.missing).length,
      custom: games.filter((g) => g.source === "custom").length,
      known: games.filter((g) => g.source === "known").length,
      heuristic: games.filter((g) => g.source === "heuristic").length,
    };
  }, [games, settings.favoriteGameIds]);

  const hasActiveFilters =
    query.trim() !== "" ||
    launcherFilter !== "all" ||
    engineFilter !== "all" ||
    statusFilter !== "all" ||
    sortBy !== "nameAsc";

  const resetFilters = useCallback(() => {
    setRawQuery("");
    setQuery("");
    setLauncherFilter("all");
    setEngineFilter("all");
    setStatusFilter("all");
    setSortBy("nameAsc");
  }, []);

  // Filtrage et Tri
  const filtered = useMemo(() => {
    const favSet = new Set(settings.favoriteGameIds ?? []);
    let list = games.filter((g) => {
      // 1. Recherche texte (nom ou chemin)
      if (query.trim()) {
        const q = query.trim().toLowerCase();
        const matchName = g.name.toLowerCase().includes(q);
        const matchPath = g.savePath.toLowerCase().includes(q);
        if (!matchName && !matchPath) return false;
      }

      // 2. Launcher
      if (launcherFilter !== "all" && (g.launcher || "other") !== launcherFilter) {
        return false;
      }

      // 3. Moteur
      if (engineFilter !== "all" && (g.engine || "custom") !== engineFilter) {
        return false;
      }

      // 4. Statut
      if (statusFilter === "favorites" && !favSet.has(g.id)) return false;
      if (statusFilter === "editable" && g.editableCount === 0) return false;
      if (statusFilter === "missing" && !g.missing) return false;
      if (statusFilter === "custom" && g.source !== "custom") return false;
      if (statusFilter === "known" && g.source !== "known") return false;
      if (statusFilter === "heuristic" && g.source !== "heuristic") return false;

      return true;
    });

    // 5. Tri
    list = [...list].sort((a, b) => {
      switch (sortBy) {
        case "nameAsc":
          return a.name.localeCompare(b.name, undefined, { sensitivity: "base" });
        case "nameDesc":
          return b.name.localeCompare(a.name, undefined, { sensitivity: "base" });
        case "dateDesc":
          return (b.lastModified ?? 0) - (a.lastModified ?? 0);
        case "sizeDesc":
          return b.sizeBytes - a.sizeBytes;
        case "filesDesc":
          return b.fileCount - a.fileCount;
        default:
          return 0;
      }
    });

    return list;
  }, [games, query, launcherFilter, engineFilter, statusFilter, sortBy, settings.favoriteGameIds]);

  const addFolder = async () => {
    try {
      const p = await api.pickPath("folder");
      if (!p) return;
      if (settings.customPaths.includes(p)) return toast.info(t("games.alreadyTracked"));
      updateSettings({ customPaths: [...settings.customPaths, p] });
    } catch (e) {
      toast.error(t("games.addFailed"), { description: errMsg(e) });
    }
  };

  return (
    <div className="flex h-full flex-col">
      {/* Header responsive */}
      <header className="mb-4 sm:mb-6 flex flex-col gap-4 lg:flex-row lg:items-center lg:justify-between">
        <div className="min-w-0">
          <h1 className="font-display text-xl sm:text-2xl font-semibold tracking-tight">
            {t("games.title")}
          </h1>
          <p className="text-xs sm:text-sm text-fg-muted truncate">{t("games.subtitle")}</p>
        </div>

        {/* Boutons d'actions adaptatifs */}
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="primary"
            size="sm"
            onClick={() => setSmartImportOpen(true)}
            title={t("smartImport.desc")}
          >
            <Download size={15} className="shrink-0" />
            <span className="hidden sm:inline">{t("smartImport.btn")}</span>
          </Button>

          <Button
            variant="glass"
            size="sm"
            onClick={() => setGlobalBackupOpen(true)}
            title={t("globalBackup.desc")}
            disabled={games.length === 0}
          >
            <Archive size={15} className="text-accent-soft shrink-0" />
            <span className="hidden sm:inline">{t("globalBackup.btn")}</span>
          </Button>

          <Button
            variant="glass"
            size="sm"
            onClick={() => setGlobalImportOpen(true)}
            title={t("globalImport.desc")}
          >
            <FolderInput size={15} className="shrink-0" />
            <span className="hidden sm:inline">{t("globalImport.btn")}</span>
          </Button>

          <Button variant="glass" size="sm" onClick={addFolder}>
            <FolderPlus size={15} className="shrink-0" />
            <span>{t("games.addFolder")}</span>
          </Button>

          <Button
            variant="glass"
            size="icon"
            onClick={() => void rescan()}
            aria-label={t("games.rescan")}
            title={t("games.rescan")}
          >
            <RefreshCw size={15} className={scanning ? "animate-spin" : ""} />
          </Button>
        </div>
      </header>

      {/* Barre de filtres et recherche réactive */}
      <div className="mb-4 sm:mb-5 flex flex-col gap-3 rounded-2xl border border-ink/10 bg-well/60 p-3 sm:p-4 backdrop-blur-sm">
        <div className="flex flex-col gap-2.5 md:flex-row md:items-center">
          {/* Recherche */}
          <div className="relative flex-1 min-w-[200px]">
            <Search size={15} className="absolute left-3 top-1/2 -translate-y-1/2 text-fg-faint" />
            <input
              className="field-input w-full pl-9 pr-8 text-xs sm:text-sm"
              placeholder={t("games.search")}
              value={rawQuery}
              onChange={(e) => setRawQuery(e.target.value)}
              aria-label={t("games.search")}
            />
            {rawQuery && (
              <button
                type="button"
                onClick={() => setRawQuery("")}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded-full p-0.5 text-fg-muted hover:bg-ink/10 hover:text-fg"
                aria-label="Effacer la recherche"
              >
                <X size={14} />
              </button>
            )}
          </div>

          {/* Sélecteurs de filtres */}
          <div className="grid grid-cols-2 gap-2 sm:flex sm:flex-wrap sm:items-center">
            {/* Launcher */}
            <div className="relative">
              <select
                className="field-input h-9 w-full sm:w-auto min-w-[130px] text-xs py-0 pl-2.5 pr-7"
                value={launcherFilter}
                onChange={(e) => setLauncherFilter(e.target.value)}
                aria-label={t("games.filterLauncher")}
                title={t("games.filterLauncher")}
              >
                <option value="all">{t("games.allLaunchers")}</option>
                {Array.from(launcherCounts.entries()).map(([launcherKey, count]) => (
                  <option key={launcherKey} value={launcherKey}>
                    {t(`launcher.${launcherKey}` as TKey)} ({count})
                  </option>
                ))}
              </select>
            </div>

            {/* Moteur */}
            <div className="relative">
              <select
                className="field-input h-9 w-full sm:w-auto min-w-[130px] text-xs py-0 pl-2.5 pr-7"
                value={engineFilter}
                onChange={(e) => setEngineFilter(e.target.value)}
                aria-label={t("games.filterEngine")}
                title={t("games.filterEngine")}
              >
                <option value="all">{t("games.allEngines")}</option>
                {Array.from(engineCounts.entries()).map(([engineKey, count]) => (
                  <option key={engineKey} value={engineKey}>
                    {t(`engine.${engineKey}` as TKey)} ({count})
                  </option>
                ))}
              </select>
            </div>

            {/* Statut */}
            <div className="relative">
              <select
                className="field-input h-9 w-full sm:w-auto min-w-[130px] text-xs py-0 pl-2.5 pr-7"
                value={statusFilter}
                onChange={(e) => setStatusFilter(e.target.value as StatusFilter)}
                aria-label={t("games.filterStatus")}
                title={t("games.filterStatus")}
              >
                <option value="all">{t("games.allStatuses")}</option>
                <option value="favorites">★ {t("games.statusFavorites")} ({statusCounts.favorites})</option>
                <option value="editable">{t("games.statusEditable")} ({statusCounts.editable})</option>
                {statusCounts.missing > 0 && (
                  <option value="missing">{t("games.statusMissing")} ({statusCounts.missing})</option>
                )}
                {statusCounts.custom > 0 && (
                  <option value="custom">{t("games.statusCustom")} ({statusCounts.custom})</option>
                )}
                <option value="known">{t("games.statusKnown")} ({statusCounts.known})</option>
                <option value="heuristic">{t("games.statusHeuristic")} ({statusCounts.heuristic})</option>
              </select>
            </div>

            {/* Tri */}
            <div className="relative">
              <select
                className="field-input h-9 w-full sm:w-auto min-w-[140px] text-xs py-0 pl-2.5 pr-7"
                value={sortBy}
                onChange={(e) => setSortBy(e.target.value as SortOption)}
                aria-label={t("games.filterSort")}
                title={t("games.filterSort")}
              >
                <option value="nameAsc">{t("games.sortNameAsc")}</option>
                <option value="nameDesc">{t("games.sortNameDesc")}</option>
                <option value="dateDesc">{t("games.sortDateDesc")}</option>
                <option value="sizeDesc">{t("games.sortSizeDesc")}</option>
                <option value="filesDesc">{t("games.sortFilesDesc")}</option>
              </select>
            </div>
          </div>
        </div>

        {/* Ligne d'état, sélecteur de disposition & réinitialisation des filtres */}
        <div className="flex flex-wrap items-center justify-between gap-2.5 border-t border-ink/5 pt-2.5 text-xs">
          <div className="flex items-center gap-2 text-fg-muted">
            <span className="font-medium text-fg-soft">
              {t("games.filterCount", { filtered: filtered.length, total: games.length })}
            </span>
            {scanning && (
              <span className="inline-flex items-center gap-1.5 text-amber-500 animate-pulse font-medium">
                <RefreshCw size={12} className="animate-spin" /> {t("sidebar.scanning")}
              </span>
            )}
          </div>

          <div className="flex items-center gap-2">
            {/* Sélecteur de mise en page (2 cols, 3 cols, 4 cols, liste) */}
            <div
              className="flex items-center rounded-xl border border-ink/10 bg-well/80 p-0.5 shadow-sm"
              role="group"
              aria-label={t("games.viewMode")}
            >
              <button
                type="button"
                onClick={() => handleViewModeChange("2")}
                className={`flex h-7 items-center gap-1 rounded-lg px-2 text-xs transition-colors ${
                  viewMode === "2"
                    ? "bg-surface text-fg font-medium shadow-xs"
                    : "text-fg-muted hover:text-fg hover:bg-ink/5"
                }`}
                title={t("games.viewCols2")}
                aria-label={t("games.viewCols2")}
              >
                <Columns2 size={13} className="shrink-0" />
                <span className="hidden xl:inline text-[11px]">2</span>
              </button>
              <button
                type="button"
                onClick={() => handleViewModeChange("3")}
                className={`flex h-7 items-center gap-1 rounded-lg px-2 text-xs transition-colors ${
                  viewMode === "3"
                    ? "bg-surface text-fg font-medium shadow-xs"
                    : "text-fg-muted hover:text-fg hover:bg-ink/5"
                }`}
                title={t("games.viewCols3")}
                aria-label={t("games.viewCols3")}
              >
                <Columns3 size={13} className="shrink-0" />
                <span className="hidden xl:inline text-[11px]">3</span>
              </button>
              <button
                type="button"
                onClick={() => handleViewModeChange("4")}
                className={`flex h-7 items-center gap-1 rounded-lg px-2 text-xs transition-colors ${
                  viewMode === "4"
                    ? "bg-surface text-fg font-medium shadow-xs"
                    : "text-fg-muted hover:text-fg hover:bg-ink/5"
                }`}
                title={t("games.viewCols4")}
                aria-label={t("games.viewCols4")}
              >
                <Columns4 size={13} className="shrink-0" />
                <span className="hidden xl:inline text-[11px]">4</span>
              </button>
              <button
                type="button"
                onClick={() => handleViewModeChange("list")}
                className={`flex h-7 items-center gap-1 rounded-lg px-2 text-xs transition-colors ${
                  viewMode === "list"
                    ? "bg-surface text-fg font-medium shadow-xs"
                    : "text-fg-muted hover:text-fg hover:bg-ink/5"
                }`}
                title={t("games.viewList")}
                aria-label={t("games.viewList")}
              >
                <List size={13} className="shrink-0" />
                <span className="hidden xl:inline text-[11px]">{t("games.viewList")}</span>
              </button>
            </div>

            {hasActiveFilters && (
              <Button
                variant="glass"
                size="sm"
                onClick={resetFilters}
                className="h-7 px-2.5 text-xs text-accent-soft hover:text-accent font-medium gap-1"
              >
                <RotateCcw size={12} /> {t("games.resetFilters")}
              </Button>
            )}
          </div>
        </div>
      </div>

      {/* Grille ou Liste réactive des jeux */}
      <div className="-mr-1 sm:-mr-2 flex-1 overflow-y-auto pr-1 sm:pr-2">
        {filtered.length === 0 && !scanning ? (
          <div className="glass mx-auto mt-12 sm:mt-16 max-w-md rounded-2xl p-6 sm:p-8 text-center">
            <div className="mx-auto mb-3 grid h-12 w-12 place-items-center rounded-xl bg-ink/5 text-fg-muted">
              {games.length === 0 ? <FolderPlus size={24} /> : <Filter size={24} />}
            </div>
            <p className="font-display text-lg font-semibold">
              {games.length === 0 ? t("games.none") : t("games.noResult")}
            </p>
            <p className="mt-2 text-sm text-fg-muted">
              {games.length === 0 ? t("games.noneBody") : t("games.noResultBody")}
            </p>
            {hasActiveFilters && games.length > 0 && (
              <Button variant="primary" className="mt-5" onClick={resetFilters}>
                <RotateCcw size={15} /> {t("games.resetFilters")}
              </Button>
            )}
            {games.length === 0 && (
              <Button variant="primary" className="mt-5" onClick={addFolder}>
                <FolderPlus size={16} /> {t("games.addFolder")}
              </Button>
            )}
          </div>
        ) : viewMode === "list" ? (
          <div className="flex flex-col gap-2.5 pb-6">
            {filtered.map((g, i) => (
              <GameCard
                key={g.id}
                game={g}
                index={i}
                variant="list"
                onBackup={handleBackup}
                onImport={setImporting}
                onEdit={handleEdit}
                onHistory={setHistory}
                onDelete={setDeleting}
              />
            ))}
          </div>
        ) : (
          <div
            className={`grid gap-3.5 sm:gap-4 md:gap-5 pb-6 ${
              viewMode === "2"
                ? "grid-cols-1 md:grid-cols-2"
                : viewMode === "3"
                ? "grid-cols-1 sm:grid-cols-2 lg:grid-cols-3"
                : "grid-cols-1 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4"
            }`}
          >
            {filtered.map((g, i) => (
              <GameCard
                key={g.id}
                game={g}
                index={i}
                variant="grid"
                onBackup={handleBackup}
                onImport={setImporting}
                onEdit={handleEdit}
                onHistory={setHistory}
                onDelete={setDeleting}
              />
            ))}
          </div>
        )}
      </div>

      {/* Dialogues */}
      <ImportDialog game={importing} onClose={() => setImporting(null)} />
      <BackupsDialog game={history} onClose={() => setHistory(null)} />
      <DeleteSaveDialog game={deleting} onClose={() => setDeleting(null)} />
      <GlobalBackupDialog open={globalBackupOpen} onClose={() => setGlobalBackupOpen(false)} games={games} />
      <GlobalImportDialog open={globalImportOpen} onClose={() => setGlobalImportOpen(false)} />
      <SmartImportDialog open={smartImportOpen} onOpenChange={setSmartImportOpen} />
    </div>
  );
}
