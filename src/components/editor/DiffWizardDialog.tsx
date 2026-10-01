import { useState, useMemo } from "react";
import {
  GitCompare,
  ArrowRight,
  FolderOpen,
  Search,
  Sparkles,
  AlertCircle,
  Zap,
} from "lucide-react";
import * as api from "@/lib/api";
import { useI18n } from "@/lib/i18n";
import { cn, errMsg } from "@/lib/utils";
import { toast } from "sonner";
import { Dialog } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";

interface DiffWizardDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  currentFile: api.EditableFile | null;
  currentGame: api.DetectedGame | null;
  availableFiles: api.EditableFile[];
  backups: api.BackupInfo[];
  onApplyChangeToEditor: (path: string[], value: unknown) => void;
}

interface DiffCandidate {
  path: string[];
  before: unknown;
  after: unknown;
  kind: "number" | "string" | "boolean" | "null";
  delta?: number;
  confidence: "high" | "medium" | "low";
  category: "money" | "level" | "stats" | "items" | "flags" | "other";
}

const MONEY_REGEX = /gold|money|cash|coin|credit|argent|gem|souls|caps|currency|fund|rupee|\bor\b/i;
const LEVEL_REGEX = /level|lvl|niveau|exp\b|xp\b|skill|rank|ap\b|sp\b|grade/i;
const STATS_REGEX = /\bhp\b|\bmp\b|\bsp\b|health|stamina|mana|attack|\batk\b|defense|\bdef\b|strength|\bstr\b|agility|\bagi\b|vitality|\bvit\b|dexterity|\bdex\b|vie|force/i;
const ITEMS_REGEX = /item|inventory|inv|bag|material|resource|potion|qty|quantity|amount|weapon|consumable/i;
const FLAGS_REGEX = /switch|flag|unlock|achievement|clear|complete|discovered|enabled|active|interrupteur|debloque/i;

function analyzeDiff(diffs: api.FieldDiff[]): DiffCandidate[] {
  return diffs.map((d) => {
    const last = (d.path[d.path.length - 1] ?? "").toLowerCase();
    const full = d.path.join(".").toLowerCase();

    let kind: DiffCandidate["kind"] = "string";
    let delta: number | undefined;

    if (typeof d.before === "number" && typeof d.after === "number") {
      kind = "number";
      delta = d.after - d.before;
    } else if (typeof d.before === "boolean" || typeof d.after === "boolean") {
      kind = "boolean";
    }

    let category: DiffCandidate["category"] = "other";
    let confidence: DiffCandidate["confidence"] = "low";

    if (MONEY_REGEX.test(last) || MONEY_REGEX.test(full)) {
      category = "money";
      confidence = "high";
    } else if (LEVEL_REGEX.test(last) || LEVEL_REGEX.test(full)) {
      category = "level";
      confidence = "high";
    } else if (STATS_REGEX.test(last) || STATS_REGEX.test(full)) {
      category = "stats";
      confidence = "high";
    } else if (ITEMS_REGEX.test(last) || ITEMS_REGEX.test(full)) {
      category = "items";
      confidence = "medium";
    } else if (FLAGS_REGEX.test(last) || FLAGS_REGEX.test(full)) {
      category = "flags";
      confidence = "medium";
    } else if (kind === "number") {
      confidence = "medium";
    }

    return {
      path: d.path,
      before: d.before,
      after: d.after,
      kind,
      delta,
      confidence,
      category,
    };
  });
}

export function DiffWizardDialog({
  open,
  onOpenChange,
  currentFile,
  currentGame,
  availableFiles,
  backups,
  onApplyChangeToEditor,
}: DiffWizardDialogProps) {
  const { t } = useI18n();

  // Mode de comparaison : "withCurrent" (comparer le fichier actif avec un autre) ou "twoFiles" (deux fichiers externes)
  const [mode, setMode] = useState<"withCurrent" | "twoFiles">("withCurrent");

  // Cible pour mode withCurrent
  const [targetType, setTargetType] = useState<"file" | "backup" | "custom">("file");
  const [selectedFilePath, setSelectedFilePath] = useState<string>("");
  const [selectedBackupId, setSelectedBackupId] = useState<string>("");
  const [customPath, setCustomPath] = useState<string>("");

  // Fichiers pour mode twoFiles
  const [fileA, setFileA] = useState<string>("");
  const [fileB, setFileB] = useState<string>("");

  // État de calcul
  const [loading, setLoading] = useState(false);
  const [candidates, setCandidates] = useState<DiffCandidate[] | null>(null);
  const [search, setSearch] = useState("");
  const [filterType, setFilterType] = useState<"all" | "number" | "increase" | "decrease" | "boolean">("all");

  const otherFiles = useMemo(() => {
    return availableFiles.filter((f) => f.path !== currentFile?.path);
  }, [availableFiles, currentFile]);

  // Choisir un fichier sur le disque
  const pickCustomFile = async (setter: (p: string) => void) => {
    try {
      const p = await api.pickPath("file");
      if (p) setter(p);
    } catch (e) {
      toast.error(t("editor.openFailed"), { description: errMsg(e) });
    }
  };

  const handleRunDiff = async () => {
    setLoading(true);
    setCandidates(null);
    try {
      let pathBefore = "";
      let pathAfter = "";

      if (mode === "withCurrent") {
        if (!currentFile) {
          toast.error(t("editor.diffWizard.noCurrentFile"));
          return;
        }

        if (targetType === "backup") {
          if (!selectedBackupId || !currentGame) {
            toast.error(t("editor.diffWizard.selectBackup"));
            return;
          }
          // Comparaison avec backup
          const diffs = await api.compareWithBackup(currentGame, selectedBackupId, currentFile.path);
          setCandidates(analyzeDiff(diffs));
          return;
        } else if (targetType === "file") {
          if (!selectedFilePath) {
            toast.error(t("editor.diffWizard.selectFile"));
            return;
          }
          pathBefore = selectedFilePath;
          pathAfter = currentFile.path;
        } else {
          if (!customPath) {
            toast.error(t("editor.diffWizard.selectFile"));
            return;
          }
          pathBefore = customPath;
          pathAfter = currentFile.path;
        }
      } else {
        if (!fileA || !fileB) {
          toast.error(t("editor.diffWizard.selectTwoFiles"));
          return;
        }
        pathBefore = fileA;
        pathAfter = fileB;
      }

      // Lecture des deux fichiers
      const [docBefore, docAfter] = await Promise.all([
        api.readSaveFile(pathBefore),
        api.readSaveFile(pathAfter),
      ]);

      // Calcul des diffs
      const diffs: api.FieldDiff[] = [];
      const beforeMap = new Map(docBefore.fields.map((f) => [JSON.stringify(f.path), f]));
      const seen = new Set<string>();

      for (const f of docAfter.fields) {
        const k = JSON.stringify(f.path);
        seen.add(k);
        const b = beforeMap.get(k);
        if (!b) {
          diffs.push({ path: f.path, before: null, after: f.value });
        } else if (JSON.stringify(b.value) !== JSON.stringify(f.value)) {
          diffs.push({ path: f.path, before: b.value, after: f.value });
        }
      }

      for (const f of docBefore.fields) {
        const k = JSON.stringify(f.path);
        if (!seen.has(k)) {
          diffs.push({ path: f.path, before: f.value, after: null });
        }
      }

      setCandidates(analyzeDiff(diffs));
    } catch (e) {
      toast.error(t("editor.compareFailed"), { description: errMsg(e) });
    } finally {
      setLoading(false);
    }
  };

  const filteredCandidates = useMemo(() => {
    if (!candidates) return [];
    return candidates.filter((c) => {
      const q = search.trim().toLowerCase();
      if (q && !c.path.join(" ").toLowerCase().includes(q)) return false;

      if (filterType === "number") return c.kind === "number";
      if (filterType === "increase") return (c.delta ?? 0) > 0;
      if (filterType === "decrease") return (c.delta ?? 0) < 0;
      if (filterType === "boolean") return c.kind === "boolean";

      return true;
    });
  }, [candidates, search, filterType]);

  const handleApply = (c: DiffCandidate, customVal?: unknown) => {
    const val = customVal !== undefined ? customVal : c.after;
    onApplyChangeToEditor(c.path, val);
    toast.success(t("editor.diffWizard.applied", { name: c.path.join(" › ") }));
  };

  const handleQuickBoost = (c: DiffCandidate, amount: number) => {
    const current = Number(c.after) || 0;
    handleApply(c, current + amount);
  };

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("editor.diffWizard.title")}
      description={t("editor.diffWizard.description")}
      className="max-w-3xl max-h-[85vh] flex flex-col overflow-hidden"
    >

        {/* Sélection des fichiers à comparer */}
        <div className="space-y-4 py-3 border-b border-ink/10">
          <div className="flex gap-2">
            <button
              onClick={() => {
                setMode("withCurrent");
                setCandidates(null);
              }}
              className={cn(
                "rounded-lg px-3 py-1.5 text-xs font-medium transition-colors",
                mode === "withCurrent"
                  ? "bg-accent/20 text-fg border border-accent/30"
                  : "bg-well text-fg-muted hover:text-fg"
              )}
            >
              {t("editor.diffWizard.modeWithCurrent")}
            </button>
            <button
              onClick={() => {
                setMode("twoFiles");
                setCandidates(null);
              }}
              className={cn(
                "rounded-lg px-3 py-1.5 text-xs font-medium transition-colors",
                mode === "twoFiles"
                  ? "bg-accent/20 text-fg border border-accent/30"
                  : "bg-well text-fg-muted hover:text-fg"
              )}
            >
              {t("editor.diffWizard.modeTwoFiles")}
            </button>
          </div>

          {mode === "withCurrent" ? (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3 items-center">
              <div className="rounded-xl border border-ink/10 bg-well/50 p-2.5">
                <span className="text-[10px] font-semibold uppercase text-fg-faint tracking-wider">
                  {t("editor.diffWizard.fileCurrent")}
                </span>
                <p className="truncate text-xs font-mono font-medium text-fg mt-0.5" title={currentFile?.relative}>
                  {currentFile?.relative || t("editor.diffWizard.noActiveFile")}
                </p>
              </div>

              <div className="rounded-xl border border-ink/10 bg-well/50 p-2.5 space-y-2">
                <div className="flex items-center justify-between">
                  <span className="text-[10px] font-semibold uppercase text-fg-faint tracking-wider">
                    {t("editor.diffWizard.compareWith")}
                  </span>
                  <div className="flex gap-1">
                    <button
                      onClick={() => setTargetType("file")}
                      className={cn(
                        "text-[10px] px-1.5 py-0.5 rounded transition-colors",
                        targetType === "file" ? "bg-accent/20 text-fg font-medium" : "text-fg-faint hover:text-fg"
                      )}
                    >
                      {t("editor.diffWizard.slotTab")}
                    </button>
                    {backups.length > 0 && (
                      <button
                        onClick={() => setTargetType("backup")}
                        className={cn(
                          "text-[10px] px-1.5 py-0.5 rounded transition-colors",
                          targetType === "backup" ? "bg-accent/20 text-fg font-medium" : "text-fg-faint hover:text-fg"
                        )}
                      >
                        {t("editor.diffWizard.backupTab")}
                      </button>
                    )}
                    <button
                      onClick={() => setTargetType("custom")}
                      className={cn(
                        "text-[10px] px-1.5 py-0.5 rounded transition-colors",
                        targetType === "custom" ? "bg-accent/20 text-fg font-medium" : "text-fg-faint hover:text-fg"
                      )}
                    >
                      {t("editor.diffWizard.diskTab")}
                    </button>
                  </div>
                </div>

                {targetType === "file" && (
                  <select
                    className="field-input h-7 text-xs w-full"
                    value={selectedFilePath}
                    onChange={(e) => setSelectedFilePath(e.target.value)}
                  >
                    <option value="">{t("editor.diffWizard.selectSlot")}</option>
                    {otherFiles.map((f) => (
                      <option key={f.path} value={f.path}>
                        {f.relative}
                      </option>
                    ))}
                  </select>
                )}

                {targetType === "backup" && (
                  <select
                    className="field-input h-7 text-xs w-full"
                    value={selectedBackupId}
                    onChange={(e) => setSelectedBackupId(e.target.value)}
                  >
                    <option value="">{t("changes.pickBackup")}</option>
                    {backups.map((b) => (
                      <option key={b.id} value={b.id}>
                        {b.label || b.id}
                      </option>
                    ))}
                  </select>
                )}

                {targetType === "custom" && (
                  <div className="flex gap-2">
                    <input
                      type="text"
                      readOnly
                      placeholder={t("editor.diffWizard.pickFilePh")}
                      value={customPath.split(/[\\/]/).pop() || ""}
                      className="field-input h-7 text-xs flex-1 truncate"
                    />
                    <Button variant="glass" size="sm" onClick={() => pickCustomFile(setCustomPath)} className="h-7 text-xs">
                      <FolderOpen size={12} />
                    </Button>
                  </div>
                )}
              </div>
            </div>
          ) : (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              <div className="rounded-xl border border-ink/10 bg-well/50 p-2.5 space-y-1.5">
                <span className="text-[10px] font-semibold uppercase text-fg-faint tracking-wider">
                  {t("editor.diffWizard.fileBefore")}
                </span>
                <div className="flex gap-2">
                  <input
                    type="text"
                    readOnly
                    placeholder={t("editor.diffWizard.pickBeforePh")}
                    value={fileA.split(/[\\/]/).pop() || ""}
                    className="field-input h-7 text-xs flex-1 truncate"
                  />
                  <Button variant="glass" size="sm" onClick={() => pickCustomFile(setFileA)} className="h-7 text-xs">
                    <FolderOpen size={12} />
                  </Button>
                </div>
              </div>

              <div className="rounded-xl border border-ink/10 bg-well/50 p-2.5 space-y-1.5">
                <span className="text-[10px] font-semibold uppercase text-fg-faint tracking-wider">
                  {t("editor.diffWizard.fileAfter")}
                </span>
                <div className="flex gap-2">
                  <input
                    type="text"
                    readOnly
                    placeholder={t("editor.diffWizard.pickAfterPh")}
                    value={fileB.split(/[\\/]/).pop() || ""}
                    className="field-input h-7 text-xs flex-1 truncate"
                  />
                  <Button variant="glass" size="sm" onClick={() => pickCustomFile(setFileB)} className="h-7 text-xs">
                    <FolderOpen size={12} />
                  </Button>
                </div>
              </div>
            </div>
          )}

          <div className="flex justify-end">
            <Button
              variant="primary"
              size="sm"
              onClick={handleRunDiff}
              disabled={loading}
              className="gap-1.5 text-xs"
            >
              <GitCompare size={14} />
              {loading ? t("changes.comparing") : t("editor.diffWizard.compareBtn")}
            </Button>
          </div>
        </div>

        {/* Résultats du comparateur */}
        <div className="flex-1 overflow-y-auto py-3 space-y-3 min-h-[220px]">
          {candidates !== null && (
            <>
              {/* Filtres des résultats */}
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="relative flex-1 max-w-xs">
                  <Search size={13} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-faint" />
                  <input
                    type="text"
                    placeholder={t("editor.searchPh")}
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                    className="field-input h-7 pl-8 text-xs w-full"
                  />
                </div>

                <div className="flex items-center gap-1">
                  {(
                    [
                      { id: "all", label: `${t("editor.filterAll")} (${candidates.length})` },
                      { id: "number", label: t("editor.filterNumbers") },
                      { id: "increase", label: "+ Augmentés" },
                      { id: "decrease", label: "- Diminués" },
                    ] as const
                  ).map((f) => (
                    <button
                      key={f.id}
                      onClick={() => setFilterType(f.id)}
                      className={cn(
                        "rounded px-2 py-0.5 text-[11px] font-medium transition-colors",
                        filterType === f.id ? "bg-accent/20 text-fg" : "text-fg-muted hover:text-fg"
                      )}
                    >
                      {f.label}
                    </button>
                  ))}
                </div>
              </div>

              {filteredCandidates.length === 0 ? (
                <div className="p-8 text-center text-fg-muted text-sm rounded-xl border border-dashed border-ink/10">
                  <AlertCircle size={20} className="mx-auto mb-1 text-fg-faint" />
                  {candidates.length === 0
                    ? t("editor.diffWizard.noDiffFound")
                    : t("editor.noMatch")}
                </div>
              ) : (
                <div className="divide-y divide-ink/5 overflow-hidden rounded-xl border border-ink/10 bg-well/30">
                  {filteredCandidates.map((c) => {
                    const label = c.path.join(" › ");
                    return (
                      <div
                        key={label}
                        className="flex flex-wrap items-center justify-between gap-3 px-3 py-2 text-xs hover:bg-ink/[0.02]"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-1.5">
                            {c.confidence === "high" && (
                              <span className="rounded bg-accent/15 px-1 py-0.2 text-[9px] font-bold text-accent-soft uppercase">
                                {c.category}
                              </span>
                            )}
                            <span className="truncate font-mono font-medium text-fg" title={label}>
                              {label}
                            </span>
                          </div>

                          <div className="flex items-center gap-2 mt-1 tabular-nums text-fg-soft font-mono">
                            <span className="text-rose-500 line-through opacity-80">
                              {c.before !== null ? String(c.before) : "—"}
                            </span>
                            <ArrowRight size={11} className="text-fg-faint" />
                            <span className="text-emerald-500 font-bold">
                              {c.after !== null ? String(c.after) : "—"}
                            </span>
                            {c.delta !== undefined && (
                              <span
                                className={cn(
                                  "rounded px-1 text-[10px] font-semibold",
                                  c.delta > 0
                                    ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-400"
                                    : "bg-rose-500/15 text-rose-600 dark:text-rose-400"
                                )}
                              >
                                {c.delta > 0 ? `+${c.delta}` : c.delta}
                              </span>
                            )}
                          </div>
                        </div>

                        {/* Raccourcis d'application */}
                        <div className="flex items-center gap-1.5">
                          {c.kind === "number" && (
                            <>
                              <button
                                type="button"
                                onClick={() => handleQuickBoost(c, 10_000)}
                                className="rounded border border-ink/10 px-1.5 py-0.5 text-[10px] font-semibold text-amber-500 hover:bg-amber-500/10"
                                title="+10 000"
                              >
                                +10k
                              </button>
                              <button
                                type="button"
                                onClick={() => handleApply(c, 999_999)}
                                className="rounded border border-ink/10 px-1.5 py-0.5 text-[10px] font-semibold text-accent-soft hover:bg-accent/10"
                                title="999 999"
                              >
                                Max
                              </button>
                            </>
                          )}

                          <Button
                            variant="glass"
                            size="sm"
                            onClick={() => handleApply(c)}
                            className="h-7 text-xs gap-1"
                          >
                            <Sparkles size={11} className="text-accent-soft" />
                            {t("editor.diffWizard.applyBtn")}
                          </Button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </>
          )}

          {candidates === null && !loading && (
            <div className="p-8 text-center text-fg-muted text-sm space-y-2">
              <Zap size={24} className="mx-auto text-accent-soft opacity-70" />
              <p className="font-medium text-fg">
                {t("editor.diffWizard.howToTitle")}
              </p>
              <p className="text-xs text-fg-faint max-w-md mx-auto">
                {t("editor.diffWizard.howToDesc")}
              </p>
            </div>
          )}
        </div>

        <div className="border-t border-ink/10 pt-3 flex justify-end">
          <Button variant="ghost" size="sm" onClick={() => onOpenChange(false)}>
            {t("common.close")}
          </Button>
        </div>
    </Dialog>
  );
}
