import { useMemo, useState, useCallback, useEffect } from "react";
import { Archive, FolderInput, FolderPlus, RefreshCw, Search } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { useApp } from "@/lib/store";
import { errMsg } from "@/lib/utils";
import { useI18n } from "@/lib/i18n";
import { Button } from "@/components/ui/button";
import { GameCard } from "@/components/GameCard";
import { BackupsDialog } from "@/components/BackupsDialog";
import { ImportDialog } from "@/components/ImportDialog";
import { DeleteSaveDialog } from "@/components/DeleteSaveDialog";
import { GlobalBackupDialog } from "@/components/GlobalBackupDialog";
import { GlobalImportDialog } from "@/components/GlobalImportDialog";

export default function Games() {
  const { games, scanning, rescan, backupGame, openEditor, settings, updateSettings } = useApp();
  const { t } = useI18n();
  const [rawQuery, setRawQuery] = useState("");
  const [query, setQuery] = useState("");
  const [importing, setImporting] = useState<api.DetectedGame | null>(null);
  const [history, setHistory] = useState<api.DetectedGame | null>(null);
  const [deleting, setDeleting] = useState<api.DetectedGame | null>(null);
  const [globalBackupOpen, setGlobalBackupOpen] = useState(false);
  const [globalImportOpen, setGlobalImportOpen] = useState(false);

  useEffect(() => {
    const timer = setTimeout(() => setQuery(rawQuery), 150);
    return () => clearTimeout(timer);
  }, [rawQuery]);

  const handleBackup = useCallback(async (game: api.DetectedGame) => {
    await backupGame(game);
  }, [backupGame]);

  const handleEdit = useCallback((game: api.DetectedGame) => openEditor(game.id), [openEditor]);

  const filtered = useMemo(
    () => games.filter((g) => g.name.toLowerCase().includes(query.trim().toLowerCase())),
    [games, query],
  );

  const addFolder = async () => {
    try {
      const p = await api.pickPath("folder");
      if (!p) return;
      if (settings.customPaths.includes(p)) return toast.info(t("games.alreadyTracked"));
      updateSettings({ customPaths: [...settings.customPaths, p] }); // déclenche un nouveau scan
    } catch (e) {
      toast.error(t("games.addFailed"), { description: errMsg(e) });
    }
  };

  return (
    <div className="flex h-full flex-col">
      <header className="mb-6 flex items-center gap-3">
        <div className="mr-auto">
          <h1 className="font-display text-2xl font-semibold">{t("games.title")}</h1>
          <p className="text-sm text-fg-muted">{t("games.subtitle")}</p>
        </div>
        <div className="relative">
          <Search size={15} className="absolute left-3 top-1/2 -translate-y-1/2 text-fg-faint" />
          <input
            className="field-input w-64 pl-9"
            placeholder={t("games.search")}
            value={rawQuery}
            onChange={(e) => setRawQuery(e.target.value)}
            aria-label={t("games.search")}
          />
        </div>
        <Button variant="glass" onClick={() => setGlobalBackupOpen(true)} title={t("globalBackup.desc")}>
          <Archive size={16} className="text-accent-soft" /> {t("globalBackup.btn")}
        </Button>
        <Button variant="glass" onClick={() => setGlobalImportOpen(true)} title={t("globalImport.desc")}>
          <FolderInput size={16} /> {t("globalImport.btn")}
        </Button>
        <Button variant="glass" onClick={addFolder}>
          <FolderPlus size={16} /> {t("games.addFolder")}
        </Button>
        <Button variant="glass" size="icon" onClick={() => void rescan()} aria-label={t("games.rescan")} title={t("games.rescan")}>
          <RefreshCw size={16} className={scanning ? "animate-spin" : ""} />
        </Button>
      </header>

      <div className="-mr-2 flex-1 overflow-y-auto pr-2">
        {filtered.length === 0 && !scanning ? (
          <div className="glass mx-auto mt-16 max-w-md rounded-2xl p-8 text-center">
            <p className="font-display text-lg font-semibold">
              {games.length === 0 ? t("games.none") : t("games.noResult")}
            </p>
            <p className="mt-2 text-sm text-fg-muted">
              {games.length === 0 ? t("games.noneBody") : t("games.noResultBody")}
            </p>
            {games.length === 0 && (
              <Button variant="primary" className="mt-5" onClick={addFolder}>
                <FolderPlus size={16} /> {t("games.addFolder")}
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

      <ImportDialog game={importing} onClose={() => setImporting(null)} />
      <BackupsDialog game={history} onClose={() => setHistory(null)} />
      <DeleteSaveDialog game={deleting} onClose={() => setDeleting(null)} />
      <GlobalBackupDialog open={globalBackupOpen} onClose={() => setGlobalBackupOpen(false)} games={games} />
      <GlobalImportDialog open={globalImportOpen} onClose={() => setGlobalImportOpen(false)} />
    </div>
  );
}
