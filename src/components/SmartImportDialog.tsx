import { useEffect, useMemo, useState } from "react";
import {
  CheckCircle2,
  Cpu,
  FileArchive,
  FileText,
  FolderOpen,
  FolderPlus,
  Search,
  ShieldCheck,
  Sparkles,
} from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { formatBytes, useI18n, type TKey } from "@/lib/i18n";
import { useApp } from "@/lib/store";
import { cn, errMsg } from "@/lib/utils";
import { Cover } from "@/components/GameCard";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

export function SmartImportDialog({ open, onOpenChange }: Props) {
  const { games, settings, rescan } = useApp();
  const { t } = useI18n();

  const [sourcePath, setSourcePath] = useState<string | null>(null);
  const [inspecting, setInspecting] = useState(false);
  const [inspection, setInspection] = useState<api.ExternalSaveInspection | null>(null);

  const [selectedMode, setSelectedMode] = useState<"suggestion" | "manual" | "custom">("suggestion");
  const [selectedSuggestionIdx, setSelectedSuggestionIdx] = useState<number>(0);
  const [manualGameId, setManualGameId] = useState<string>("");
  const [manualSearch, setManualSearch] = useState("");
  const [customGameName, setCustomGameName] = useState("");
  const [customTargetPath, setCustomTargetPath] = useState("");
  const [installing, setInstalling] = useState(false);

  useEffect(() => {
    if (!open) return;
    setSourcePath(null);
    setInspection(null);
    setSelectedMode("suggestion");
    setSelectedSuggestionIdx(0);
    setManualGameId("");
    setManualSearch("");
    setCustomGameName("");
    setCustomTargetPath("");
  }, [open]);

  const handlePickSource = async (kind: "zip" | "folder" | "file") => {
    try {
      const p = await api.pickPath(kind);
      if (!p) return;
      setSourcePath(p);
      setInspecting(true);
      setInspection(null);
      const res = await api.inspectExternalSave(p, games);
      setInspection(res);
      if (res.suggestions.length > 0) {
        setSelectedMode("suggestion");
        setSelectedSuggestionIdx(0);
      } else {
        setSelectedMode("manual");
      }
    } catch (e) {
      toast.error(t("smartImport.inspectFailed"), { description: errMsg(e) });
    } finally {
      setInspecting(false);
    }
  };

  const handlePickCustomFolder = async () => {
    try {
      const p = await api.pickPath("folder");
      if (p) {
        setCustomTargetPath(p);
        if (!customGameName.trim()) {
          const folderName = p.split(/[\\/]/).filter(Boolean).pop() ?? "";
          setCustomGameName(folderName);
        }
      }
    } catch (e) {
      toast.error(t("import.pickFailed"), { description: errMsg(e) });
    }
  };

  const filteredManualGames = useMemo(() => {
    const q = manualSearch.trim().toLowerCase();
    return games.filter((g) => !q || g.name.toLowerCase().includes(q) || g.savePath.toLowerCase().includes(q));
  }, [games, manualSearch]);

  const targetSummary = useMemo(() => {
    if (selectedMode === "suggestion" && inspection && inspection.suggestions[selectedSuggestionIdx]) {
      const s = inspection.suggestions[selectedSuggestionIdx];
      return {
        gameId: s.gameId ?? null,
        gameName: s.gameName,
        savePath: s.targetSavePath,
      };
    }
    if (selectedMode === "manual" && manualGameId) {
      const g = games.find((x) => x.id === manualGameId);
      if (g) return { gameId: g.id, gameName: g.name, savePath: g.savePath };
    }
    if (selectedMode === "custom" && customGameName.trim() && customTargetPath.trim()) {
      return {
        gameId: null,
        gameName: customGameName.trim(),
        savePath: customTargetPath.trim(),
      };
    }
    return null;
  }, [selectedMode, inspection, selectedSuggestionIdx, manualGameId, games, customGameName, customTargetPath]);

  const handleInstall = async () => {
    if (!sourcePath || !targetSummary) return;
    setInstalling(true);
    try {
      await api.installExternalSave(
        sourcePath,
        targetSummary.gameId,
        targetSummary.gameName,
        targetSummary.savePath,
        settings.maxBackups,
      );
      toast.success(t("smartImport.done"), {
        description: t("smartImport.doneDesc", { name: targetSummary.gameName }),
      });
      onOpenChange(false);
      await rescan();
    } catch (e) {
      toast.error(t("import.failed"), { description: errMsg(e) });
    } finally {
      setInstalling(false);
    }
  };

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("smartImport.title")}
      description={t("smartImport.desc")}
      className="w-[min(760px,95vw)] max-h-[88vh] flex flex-col overflow-hidden"
    >
      <div className="min-h-0 flex-1 space-y-4 overflow-y-auto pr-1 pb-2">
        {/* Étape 1 : Choisir le fichier/dossier téléchargé */}
        <div className="space-y-2">
          <p className="text-xs font-semibold uppercase tracking-wider text-fg-faint">
            {t("smartImport.step1")}
          </p>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
            {(
              [
                { kind: "zip" as const, icon: FileArchive, label: t("import.zip") },
                { kind: "folder" as const, icon: FolderOpen, label: t("import.folder") },
                { kind: "file" as const, icon: FileText, label: t("import.file") },
              ]
            ).map(({ kind, icon: Icon, label }) => (
              <button
                key={kind}
                type="button"
                onClick={() => void handlePickSource(kind)}
                disabled={inspecting || installing}
                className="flex flex-col items-center gap-1.5 rounded-xl border border-ink/10 bg-well/70 p-3.5 text-xs font-medium text-fg transition-all hover:border-accent/45 hover:bg-accent/10 cursor-pointer"
              >
                <Icon size={20} className="text-accent-soft" />
                <span>{label}</span>
              </button>
            ))}
          </div>

          {sourcePath && (
            <div className="rounded-xl border border-ink/10 bg-well px-3 py-2 text-xs">
              <p className="truncate font-mono text-fg-soft" title={sourcePath}>
                {sourcePath}
              </p>
              {inspecting ? (
                <p className="mt-1 text-accent-soft animate-pulse">{t("smartImport.analyzing")}</p>
              ) : (
                inspection && (
                  <div className="mt-1.5 flex flex-wrap items-center gap-2 text-[11px] text-fg-muted">
                    <span>
                      {t("smartImport.summary", {
                        count: inspection.fileCount,
                        size: formatBytes(inspection.totalSizeBytes),
                      })}
                    </span>
                    {inspection.detectedEngine && (
                      <span className="inline-flex items-center gap-1 rounded-md border border-accent/30 bg-accent/15 px-1.5 py-0.5 font-medium text-accent-soft">
                        <Cpu size={11} />
                        {t(`engine.${inspection.detectedEngine}` as TKey)}
                      </span>
                    )}
                    {inspection.sampleFiles.length > 0 && (
                      <span className="truncate font-mono text-fg-faint">
                        · {inspection.sampleFiles.slice(0, 3).join(", ")}
                        {inspection.sampleFiles.length > 3 ? "…" : ""}
                      </span>
                    )}
                  </div>
                )
              )}
            </div>
          )}
        </div>

        {/* Étape 2 : Suggestion intelligente ou sélection manuelle */}
        {inspection && !inspecting && (
          <div className="space-y-3 border-t border-ink/10 pt-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="text-xs font-semibold uppercase tracking-wider text-fg-faint">
                {t("smartImport.step2")}
              </p>
              <div className="flex flex-wrap gap-1.5">
                {inspection.suggestions.length > 0 && (
                  <button
                    type="button"
                    onClick={() => setSelectedMode("suggestion")}
                    className={cn(
                      "rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer",
                      selectedMode === "suggestion"
                        ? "border-accent bg-accent/20 text-fg"
                        : "border-ink/10 text-fg-muted hover:text-fg",
                    )}
                  >
                    <Sparkles size={11} className="inline mr-1 text-accent-soft" />
                    {t("smartImport.tabSuggested")} ({inspection.suggestions.length})
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => setSelectedMode("manual")}
                  className={cn(
                    "rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer",
                    selectedMode === "manual"
                      ? "border-accent bg-accent/20 text-fg"
                      : "border-ink/10 text-fg-muted hover:text-fg",
                  )}
                >
                  {t("smartImport.tabManual")}
                </button>
                <button
                  type="button"
                  onClick={() => setSelectedMode("custom")}
                  className={cn(
                    "rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors cursor-pointer",
                    selectedMode === "custom"
                      ? "border-accent bg-accent/20 text-fg"
                      : "border-ink/10 text-fg-muted hover:text-fg",
                  )}
                >
                  {t("smartImport.tabCustom")}
                </button>
              </div>
            </div>

            {selectedMode === "suggestion" && inspection.suggestions.length > 0 && (
              <div className="space-y-2">
                {inspection.suggestions.map((s, idx) => {
                  const active = selectedSuggestionIdx === idx;
                  return (
                    <button
                      key={`${s.gameName}-${s.targetSavePath}`}
                      type="button"
                      onClick={() => setSelectedSuggestionIdx(idx)}
                      className={cn(
                        "flex w-full items-center gap-3 rounded-xl border p-2.5 text-left transition-all cursor-pointer",
                        active
                          ? "border-accent/60 bg-accent/15 shadow-xs"
                          : "border-ink/10 bg-well/60 hover:border-ink/25",
                      )}
                    >
                      <div className="h-12 w-20 shrink-0 overflow-hidden rounded-lg border border-ink/10 bg-void/50">
                        <Cover name={s.gameName} steamAppId={s.steamAppId} engine={s.engine} className="h-full w-full" />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="truncate font-display text-sm font-semibold text-fg">
                            {s.gameName}
                          </span>
                          <span className="rounded-md bg-accent/20 px-1.5 py-0.5 text-[10px] font-bold text-accent-soft">
                            {s.confidence}%
                          </span>
                          <span className="text-[11px] text-fg-muted">{s.reason}</span>
                        </div>
                        <p className="mt-0.5 truncate font-mono text-[11px] text-fg-faint" title={s.targetSavePath}>
                          {s.targetSavePath}
                        </p>
                      </div>
                      {active && <CheckCircle2 size={18} className="shrink-0 text-accent-soft" />}
                    </button>
                  );
                })}
              </div>
            )}

            {selectedMode === "manual" && (
              <div className="space-y-2">
                {inspection.suggestions.length === 0 && (
                  <p className="text-xs text-amber-600 dark:text-amber-300">{t("smartImport.noAutoMatch")}</p>
                )}
                <div className="relative">
                  <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-fg-faint" />
                  <input
                    className="field-input h-9 w-full pl-9 text-xs"
                    placeholder={t("smartImport.searchGamePh")}
                    value={manualSearch}
                    onChange={(e) => setManualSearch(e.target.value)}
                  />
                </div>
                <div className="max-h-52 space-y-1.5 overflow-y-auto pr-1">
                  {filteredManualGames.map((g) => {
                    const active = manualGameId === g.id;
                    return (
                      <button
                        key={g.id}
                        type="button"
                        onClick={() => setManualGameId(g.id)}
                        className={cn(
                          "flex w-full items-center gap-3 rounded-xl border px-3 py-2 text-left transition-colors cursor-pointer",
                          active
                            ? "border-accent/60 bg-accent/15"
                            : "border-ink/10 bg-well/60 hover:border-ink/25",
                        )}
                      >
                        <div className="h-9 w-16 shrink-0 overflow-hidden rounded-md border border-ink/10">
                          <Cover name={g.name} steamAppId={g.steamAppId} engine={g.engine} className="h-full w-full" />
                        </div>
                        <div className="min-w-0 flex-1">
                          <p className="truncate text-xs font-semibold text-fg">{g.name}</p>
                          <p className="truncate font-mono text-[10px] text-fg-faint">{g.savePath}</p>
                        </div>
                        {active && <CheckCircle2 size={16} className="shrink-0 text-accent-soft" />}
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            {selectedMode === "custom" && (
              <div className="space-y-3 rounded-xl border border-ink/10 bg-well/60 p-3.5">
                <div>
                  <label className="mb-1 block text-xs font-medium text-fg-muted">
                    {t("smartImport.customNameLabel")}
                  </label>
                  <input
                    className="field-input h-9 w-full text-xs"
                    placeholder={t("smartImport.customNamePh")}
                    value={customGameName}
                    onChange={(e) => setCustomGameName(e.target.value)}
                  />
                </div>
                <div>
                  <label className="mb-1 block text-xs font-medium text-fg-muted">
                    {t("smartImport.customPathLabel")}
                  </label>
                  <div className="flex gap-2">
                    <input
                      className="field-input h-9 flex-1 font-mono text-xs"
                      placeholder="C:\Users\...\Saved Games\..."
                      value={customTargetPath}
                      onChange={(e) => setCustomTargetPath(e.target.value)}
                    />
                    <Button variant="glass" size="sm" type="button" onClick={() => void handlePickCustomFolder()}>
                      <FolderPlus size={14} />
                      {t("smartImport.browse")}
                    </Button>
                  </div>
                </div>
              </div>
            )}

            <div className="flex items-start gap-2 rounded-xl border border-accent/25 bg-accent/10 px-3 py-2 text-xs text-fg-soft">
              <ShieldCheck size={15} className="mt-0.5 shrink-0 text-accent-soft" />
              <span>{t("import.note")}</span>
            </div>
          </div>
        )}
      </div>

      <div className="mt-4 shrink-0 flex items-center justify-end gap-2 border-t border-ink/10 pt-3">
        <Button variant="ghost" onClick={() => onOpenChange(false)}>
          {t("common.cancel")}
        </Button>
        <Button
          variant="primary"
          disabled={!sourcePath || !targetSummary || inspecting || installing}
          onClick={() => void handleInstall()}
        >
          {installing ? t("import.running") : t("smartImport.installBtn")}
        </Button>
      </div>
    </Dialog>
  );
}
