import { useCallback, useEffect, useMemo, useState, lazy, Suspense } from "react";
import {
  AlertTriangle,
  ArrowUpDown,
  CheckSquare,
  Code,
  Copy,
  ExternalLink,
  FileJson,
  FolderOpen,
  GitCompare,
  KeyRound,
  ListChecks,
  LockOpen,
  Plus,
  Redo2,
  RefreshCw,
  Save,
  SaveAll,
  Search,
  ShieldCheck,
  Sparkles,
  Square,
  Target,
  Trash2,
  Undo2,
  X,
} from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { useApp } from "@/lib/store";
import { cn, errMsg } from "@/lib/utils";
import { formatBytes, formatDateTime, tr, useI18n } from "@/lib/i18n";
import { Button } from "@/components/ui/button";
import { Cover } from "@/components/GameCard";
import { FieldRow } from "@/components/editor/FieldRow";
import { ChangesPanel, type PendingChange } from "@/components/editor/ChangesPanel";
import { type BinEdit } from "@/components/editor/BinaryScanner";
import { AddFieldDialog } from "@/components/editor/AddFieldDialog";
import { PasteCodeDialog } from "@/components/editor/PasteCodeDialog";
import { BulkActionsBar } from "@/components/editor/BulkActionsBar";
import { FieldGroup } from "@/components/editor/FieldGroup";
import { DeleteFilesDialog } from "@/components/editor/DeleteFilesDialog";
import { QuickFieldEditor, classifyField } from "@/components/editor/QuickFieldEditor";

const HexInspector = lazy(() => import("@/components/editor/HexInspector").then(m => ({ default: m.HexInspector })));
const BinaryScanner = lazy(() => import("@/components/editor/BinaryScanner").then(m => ({ default: m.BinaryScanner })));
const RawTextEditor = lazy(() => import("@/components/editor/RawTextEditor").then(m => ({ default: m.RawTextEditor })));
const DiffWizardDialog = lazy(() => import("@/components/editor/DiffWizardDialog").then(m => ({ default: m.DiffWizardDialog })));
const RpgMakerInspector = lazy(() => import("@/components/editor/RpgMakerInspector").then(m => ({ default: m.RpgMakerInspector })));
const DecryptDialog = lazy(() => import("@/components/editor/DecryptDialog").then(m => ({ default: m.DecryptDialog })));
const SqliteInspector = lazy(() => import("@/components/editor/SqliteInspector").then(m => ({ default: m.SqliteInspector })));
const UnrealGvasInspector = lazy(() => import("@/components/editor/EngineInspectors").then(m => ({ default: m.UnrealGvasInspector })));
const UnityEs3Inspector = lazy(() => import("@/components/editor/EngineInspectors").then(m => ({ default: m.UnityEs3Inspector })));
const GodotInspector = lazy(() => import("@/components/editor/EngineInspectors").then(m => ({ default: m.GodotInspector })));
const FromSoftInspector = lazy(() => import("@/components/editor/EngineInspectors").then(m => ({ default: m.FromSoftInspector })));

function isRpgMakerSave(fields: api.Field[]): boolean {
  return fields.some((f) => {
    const root = f.path[0];
    return (
      root === "$gameParty" ||
      root === "$gameActors" ||
      root === "$gameVariables" ||
      root === "$gameSwitches" ||
      root === "$gameSystem"
    );
  });
}

const keyOf = (path: string[]) => JSON.stringify(path);
const KEY_RE = /gold|money|cash|coin|credit|argent|gem|health|\bhp\b|mana|level|niveau|\bxp\b|exp|score|souls|currency|points?/i;
const LAYER_LABEL: Record<string, string> = {
  gzip: "GZIP", zlib: "ZLIB", zstd: "ZSTD", lz4: "LZ4", deflate: "Deflate", url: "URL", base64: "Base64", hex: "Hex", fallout_shelter: "Fallout Shelter (AES)", hollow_knight: "Hollow Knight", hollow_knight_aes: "Hollow Knight (AES)", koei_aot2: "Koei AOT2 (LCG + sum16)", guigu_cache: "Tale of Immortal (.cache)", lzstring: "LZString", unity_binary: "Unity Binary", unity_pipes: "Unity Pipes",
  utf16le: "UTF-16", utf16le_nobom: "UTF-16", utf16be: "UTF-16 BE", utf8bom: "UTF-8 BOM", palworld: "PlZ", palworld_oodle: "PlM (Oodle)",
  len32_zlib: "Len32+ZLIB", len32_be_zlib: "Len32-BE+ZLIB", nullpad: "Zero-Padded",
};
type Tab = "quick" | "rpgmaker" | "inspector" | "sqlite" | "fields" | "raw" | "changes" | "scanner" | "hex";
type FilterKind = "all" | "number" | "string" | "boolean" | "modified";

function diffLocal(a: api.Field[], b: api.Field[]): api.FieldDiff[] {
  const before = new Map(a.map((f) => [keyOf(f.path), f]));
  const seen = new Set<string>();
  const out: api.FieldDiff[] = [];
  for (const f of b) {
    const k = keyOf(f.path);
    seen.add(k);
    const o = before.get(k);
    if (!o) out.push({ path: f.path, before: null, after: f.value });
    else if (o.value !== f.value) out.push({ path: f.path, before: o.value, after: f.value });
  }
  for (const f of a) if (!seen.has(keyOf(f.path))) out.push({ path: f.path, before: f.value, after: null });
  return out.slice(0, 2000);
}

export default function Editor() {
  const { games, editorGameId, openEditor, settings, backupGame, rescan } = useApp();
  const { t } = useI18n();
  const game = games.find((g) => g.id === editorGameId) ?? null;

  const [standalone, setStandalone] = useState<api.EditableFile | null>(null);
  const [isPastedCode, setIsPastedCode] = useState(false);
  const [pastedCode, setPastedCode] = useState("");
  const [pasteCodeOpen, setPasteCodeOpen] = useState(false);
  const [files, setFiles] = useState<api.EditableFile[]>([]);
  const [file, setFile] = useState<api.EditableFile | null>(null);
  const [doc, setDoc] = useState<api.SaveDocument | null>(null);
  const [rawText, setRawText] = useState("");
  const [edits, setEditsRaw] = useState<Record<string, unknown>>({});
  const [undoStack, setUndoStack] = useState<Record<string, unknown>[]>([]);
  const [redoStack, setRedoStack] = useState<Record<string, unknown>[]>([]);
  const [binEdits, setBinEdits] = useState<Record<number, BinEdit>>({});
  const [sqlEdits, setSqlEdits] = useState<Record<string, api.SqliteCellEdit>>({});

  const setEdits = useCallback(
    (updater: Record<string, unknown> | ((prev: Record<string, unknown>) => Record<string, unknown>)) => {
      setEditsRaw((prev) => {
        const next = typeof updater === "function" ? updater(prev) : updater;
        setUndoStack((s) => [...s.slice(-39), prev]);
        setRedoStack([]);
        return next;
      });
    },
    [],
  );

  const resetEditsHistory = useCallback(() => {
    setEditsRaw({});
    setUndoStack([]);
    setRedoStack([]);
  }, []);

  const handleUndoStep = useCallback(() => {
    setUndoStack((u) => {
      if (u.length === 0) return u;
      const previous = u[u.length - 1];
      setEditsRaw((cur) => {
        setRedoStack((r) => [...r, cur]);
        return previous;
      });
      return u.slice(0, -1);
    });
  }, []);

  const handleRedoStep = useCallback(() => {
    setRedoStack((r) => {
      if (r.length === 0) return r;
      const next = r[r.length - 1];
      setEditsRaw((cur) => {
        setUndoStack((u) => [...u, cur]);
        return next;
      });
      return r.slice(0, -1);
    });
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable)) {
        return;
      }
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === "z") {
        if (undoStack.length > 0) {
          e.preventDefault();
          handleUndoStep();
        }
      } else if (
        ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "y") ||
        ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === "z")
      ) {
        if (redoStack.length > 0) {
          e.preventDefault();
          handleRedoStep();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [undoStack.length, redoStack.length, handleUndoStep, handleRedoStep]);
  const [tab, setTab] = useState<Tab>("quick");
  const [filterKind, setFilterKind] = useState<FilterKind>("all");
  const [addFieldOpen, setAddFieldOpen] = useState(false);
  const [diffWizardOpen, setDiffWizardOpen] = useState(false);
  const [decryptOpen, setDecryptOpen] = useState(false);
  const [activeDecryptSpec, setActiveDecryptSpec] = useState<api.DecryptSpec | null>(null);
  const [searchExact, setSearchExact] = useState(false);
  const [rawQuery, setRawQuery] = useState("");
  const [query, setQuery] = useState("");

  useEffect(() => {
    const timer = setTimeout(() => setQuery(rawQuery), 200);
    return () => clearTimeout(timer);
  }, [rawQuery]);

  const [saving, setSaving] = useState(false);
  const [snapshot, setSnapshot] = useState<{ path: string; fields: api.Field[] } | null>(null);
  const [backups, setBackups] = useState<api.BackupInfo[]>([]);
  const [backupId, setBackupId] = useState("");
  const [backupDiff, setBackupDiff] = useState<api.FieldDiff[] | null>(null);
  const [comparing, setComparing] = useState(false);

  // Filtrage, tri, suppression et sélection multiple de fichiers de sauvegarde
  const [fileQuery, setFileQuery] = useState("");
  const [fileSort, setFileSort] = useState<"nameAsc" | "nameDesc" | "dateDesc" | "dateAsc" | "sizeDesc">(() => {
    try {
      const saved = localStorage.getItem("savevault.editor_file_sort");
      if (saved === "nameAsc" || saved === "nameDesc" || saved === "dateDesc" || saved === "dateAsc" || saved === "sizeDesc") {
        return saved;
      }
    } catch {}
    return "nameAsc";
  });
  const handleFileSortChange = (next: "nameAsc" | "nameDesc" | "dateDesc" | "dateAsc" | "sizeDesc") => {
    setFileSort(next);
    try {
      localStorage.setItem("savevault.editor_file_sort", next);
    } catch {}
  };
  const filteredFiles = useMemo(() => {
    const q = fileQuery.trim().toLowerCase();
    const list = q ? files.filter((f) => f.relative.toLowerCase().includes(q)) : [...files];
    list.sort((a, b) => {
      switch (fileSort) {
        case "nameDesc":
          return b.relative.localeCompare(a.relative, undefined, { numeric: true, sensitivity: "base" });
        case "dateDesc":
          return (b.modified ?? 0) - (a.modified ?? 0) || a.relative.localeCompare(b.relative);
        case "dateAsc":
          return (a.modified ?? 0) - (b.modified ?? 0) || a.relative.localeCompare(b.relative);
        case "sizeDesc":
          return b.sizeBytes - a.sizeBytes || a.relative.localeCompare(b.relative);
        case "nameAsc":
        default:
          return a.relative.localeCompare(b.relative, undefined, { numeric: true, sensitivity: "base" });
      }
    });
    return list;
  }, [files, fileQuery, fileSort]);

  const [deleteFilesOpen, setDeleteFilesOpen] = useState(false);
  const [filesToDelete, setFilesToDelete] = useState<api.EditableFile[]>([]);
  const [isSelectionMode, setIsSelectionMode] = useState(false);
  const [selectedFilePaths, setSelectedFilePaths] = useState<Set<string>>(new Set());

  const load = useCallback(async (f: api.EditableFile, specOverride?: api.DecryptSpec | null) => {
    try {
      const effectiveSpec = specOverride !== undefined ? specOverride : activeDecryptSpec;
      let d: api.SaveDocument;
      if (effectiveSpec) {
        d = (await api.decryptSavePreview(f.path, effectiveSpec)).document;
      } else {
        d = await api.readSaveFile(f.path);
        // Si aucun profil n'est actif mais qu'un profil mémorisé existe dans le trousseau pour ce jeu/fichier, le tenter si binaire
        if (d.format === "binary") {
          const baseName = f.relative.split("/").pop() ?? f.relative;
          const savedSpec =
            settings.savedCryptoSpecs?.[`${game?.id ?? ""}:${baseName}`] ??
            settings.savedCryptoSpecs?.[`${game?.id ?? ""}:${f.relative}`] ??
            settings.savedCryptoSpecs?.[baseName];
          if (savedSpec) {
            try {
              const prev = await api.decryptSavePreview(f.path, savedSpec);
              if (prev.document.format !== "binary") {
                d = prev.document;
                setActiveDecryptSpec(savedSpec);
              }
            } catch {}
          }
        }
        if (d.autoDecrypt) {
          setActiveDecryptSpec(d.autoDecrypt.spec);
          toast.success(t("decrypt.autoUnlockedToast", { method: d.autoDecrypt.title, format: d.format.toUpperCase() }));
        }
      }
      setDoc(d);
      setRawText(d.rawText ?? "");
      resetEditsHistory();
      setBinEdits({});
      setSqlEdits({});
      return d;
    } catch (e) {
      setDoc(null);
      setRawText("");
      toast.error(tr("editor.unreadable"), { description: errMsg(e) });
      return null;
    }
  }, [activeDecryptSpec, game?.id, resetEditsHistory, settings.savedCryptoSpecs, t]);

  const select = useCallback(async (f: api.EditableFile) => {
    setFile(f); setQuery(""); setBackupId(""); setBackupDiff(null); setSnapshot(null); setFilterKind("all");
    setActiveDecryptSpec(null);
    const d = await load(f, null);
    if (d) {
      if (d.format === "sqlite") {
        setTab("sqlite");
      } else if (d.format === "binary") {
        setTab("scanner");
      } else if (isRpgMakerSave(d.fields)) {
        setTab("rpgmaker");
      } else if (settings.defaultEditorTab === "fields") {
        setTab("fields");
      } else if (settings.defaultEditorTab === "quick") {
        setTab("quick");
      } else {
        const quickCount = d.fields.reduce((acc, fld) => acc + (classifyField(fld) ? 1 : 0), 0);
        setTab(quickCount > 0 ? "quick" : "fields");
      }
    }
  }, [load, settings.defaultEditorTab]);

  // Changement de jeu : on repart de zéro et on liste ses fichiers.
  useEffect(() => {
    setFile(null); setDoc(null); setRawText(""); resetEditsHistory(); setBinEdits({}); setSqlEdits({}); setFiles([]); setIsPastedCode(false);
    setFileQuery("");
    setActiveDecryptSpec(null);
    setFilesToDelete([]); setDeleteFilesOpen(false); setIsSelectionMode(false); setSelectedFilePaths(new Set());
    if (!game) return;
    setStandalone(null);
    api.listEditableFiles(game.savePath).then(setFiles).catch((e) => toast.error(tr("editor.readFailed"), { description: errMsg(e) }));
  }, [game, resetEditsHistory]);

  const handleFilesDeleted = useCallback(async () => {
    if (!game) return;
    try {
      const updatedFiles = await api.listEditableFiles(game.savePath);
      setFiles(updatedFiles);

      // Si le fichier actif a été supprimé, sélectionner le premier restant ou vider l'éditeur
      if (file && !updatedFiles.some((f) => f.path === file.path)) {
        if (updatedFiles.length > 0) {
          void select(updatedFiles[0]);
        } else {
          setFile(null);
          setDoc(null);
          setRawText("");
          resetEditsHistory();
          setBinEdits({});
        }
      }

      setIsSelectionMode(false);
      setSelectedFilePaths(new Set());
      setFilesToDelete([]);
      void rescan();
    } catch (e) {
      toast.error(t("editor.readFailed"), { description: errMsg(e) });
    }
  }, [game, file, select, rescan, t, resetEditsHistory]);

  const toggleSelectFile = (filePath: string) => {
    setSelectedFilePaths((prev) => {
      const next = new Set(prev);
      if (next.has(filePath)) next.delete(filePath);
      else next.add(filePath);
      return next;
    });
  };

  const selectAllFiles = () => {
    setSelectedFilePaths(new Set(filteredFiles.map((f) => f.path)));
  };

  const deselectAllFiles = () => {
    setSelectedFilePaths(new Set());
  };

  const handleOpenBulkDelete = () => {
    const toDelete = files.filter((f) => selectedFilePaths.has(f.path));
    if (toDelete.length === 0) return;
    setFilesToDelete(toDelete);
    setDeleteFilesOpen(true);
  };

  const handleSingleDelete = (f: api.EditableFile) => {
    setFilesToDelete([f]);
    setDeleteFilesOpen(true);
  };

  // Fichier ouvert hors jeu
  useEffect(() => {
    if (standalone && !isPastedCode) void select(standalone);
  }, [standalone, isPastedCode, select]);

  // Liste des backups pour la comparaison (Champs & Hex Diff)
  useEffect(() => {
    if (game && (tab === "changes" || tab === "hex")) api.listBackups(game.id).then(setBackups).catch(() => setBackups([]));
  }, [game, tab, file]);

  const openFile = async () => {
    try {
      const p = await api.pickPath("file");
      if (!p) return;
      openEditor(null);
      setIsPastedCode(false);
      setStandalone({ path: p, relative: p.split(/[\\/]/).pop() ?? p, format: "", sizeBytes: 0, modified: null });
    } catch (e) {
      toast.error(t("editor.openFailed"), { description: errMsg(e) });
    }
  };

  const handleCodeLoaded = (loadedDoc: api.SaveDocument, rawCode: string) => {
    openEditor(null);
    setIsPastedCode(true);
    setPastedCode(rawCode);
    const mockFile: api.EditableFile = {
      path: "pasted_save_code",
      relative: "savegame.txt",
      format: loadedDoc.format,
      sizeBytes: rawCode.length,
      modified: null,
    };
    setStandalone(mockFile);
    setFile(mockFile);
    setDoc(loadedDoc);
    setRawText(loadedDoc.rawText ?? rawCode);
    setEdits({});
    setBinEdits({});
    setQuery("");
    setFilterKind("all");
    const quickCount = loadedDoc.fields.reduce((acc, fld) => acc + (classifyField(fld) ? 1 : 0), 0);
    setTab(
      loadedDoc.format === "binary"
        ? "scanner"
        : isRpgMakerSave(loadedDoc.fields)
        ? "rpgmaker"
        : quickCount > 0
        ? "quick"
        : "fields"
    );
  };

  const closeFile = () => {
    setStandalone(null);
    setFile(null);
    setDoc(null);
    setRawText("");
    setIsPastedCode(false);
    setActiveDecryptSpec(null);
    openEditor(null);
  };

  const handleUnlockedDoc = (unlockedDoc: api.SaveDocument, spec: api.DecryptSpec) => {
    setActiveDecryptSpec(spec);
    setDoc(unlockedDoc);
    setRawText(unlockedDoc.rawText ?? "");
    setEdits({});
    setBinEdits({});
    setQuery("");
    setFilterKind("all");
    if (unlockedDoc.format === "binary") {
      setTab("scanner");
    } else if (isRpgMakerSave(unlockedDoc.fields)) {
      setTab("rpgmaker");
    } else {
      const quickCount = unlockedDoc.fields.reduce((acc, fld) => acc + (classifyField(fld) ? 1 : 0), 0);
      setTab(quickCount > 0 ? "quick" : "fields");
    }
  };

  const labelOf = (f: api.Field) => (f.path.length > 1 ? f.path.slice(1).join(" › ") : f.path[0] || t("editor.rootValue"));
  const groupOf = (f: api.Field) => (f.path.length > 1 ? f.path[0] : doc?.format === "ini" ? f.path[0] || t("editor.general") : t("editor.general"));

  const isBinary = doc?.format === "binary";

  const changes: api.FieldChange[] = useMemo(() => {
    return (doc?.fields ?? [])
      .filter((f) => keyOf(f.path) in edits && edits[keyOf(f.path)] !== f.value)
      .map((f) => ({ path: f.path, value: edits[keyOf(f.path)] }));
  }, [doc, edits]);

  const pending: PendingChange[] = useMemo(() => {
    return (doc?.fields ?? [])
      .filter((f) => keyOf(f.path) in edits && edits[keyOf(f.path)] !== f.value)
      .map((f) => ({ key: keyOf(f.path), path: f.path, before: f.value, after: edits[keyOf(f.path)] }));
  }, [doc, edits]);

  const { keyFields, groups, allFiltered, counts } = useMemo(() => {
    const q = query.trim().toLowerCase();
    const allFields = doc?.fields ?? [];
    const numbers = allFields.filter((f) => f.kind === "number").length;
    const strings = allFields.filter((f) => f.kind === "string").length;
    const booleans = allFields.filter((f) => f.kind === "boolean").length;

    const filtered = allFields.filter((f) => {
      const k = keyOf(f.path);
      const curr = k in edits ? edits[k] : f.value;
      const strVal = String(curr);

      if (q) {
        if (searchExact) {
          if (strVal.toLowerCase() !== q) return false;
        } else {
          if (!`${f.path.join(" ")} ${strVal}`.toLowerCase().includes(q)) {
            return false;
          }
        }
      }
      if (filterKind === "number") return f.kind === "number";
      if (filterKind === "string") return f.kind === "string";
      if (filterKind === "boolean") return f.kind === "boolean";
      if (filterKind === "modified") {
        return k in edits && edits[k] !== f.value;
      }
      return true;
    });

    const key = filtered.filter((f) => f.kind === "number" && KEY_RE.test(f.path[f.path.length - 1] ?? "")).slice(0, 12);
    const keySet = new Set(key.map((f) => keyOf(f.path)));
    const g = new Map<string, api.Field[]>();
    for (const f of filtered) {
      if (keySet.has(keyOf(f.path))) continue;
      const name = groupOf(f);
      const list = g.get(name);
      if (list) list.push(f);
      else g.set(name, [f]);
    }
    return {
      keyFields: key,
      groups: [...g.entries()],
      allFiltered: filtered,
      counts: { all: allFields.length, number: numbers, string: strings, boolean: booleans },
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [doc, query, searchExact, filterKind, edits, t]);

  const existingSections = useMemo(() => {
    const s = new Set<string>();
    for (const f of doc?.fields ?? []) {
      if (f.path.length > 1) s.add(f.path[0]);
    }
    return [...s];
  }, [doc]);

  const handleAddField = (path: string[], kind: api.FieldKind, value: unknown) => {
    if (!doc) return;
    const newField: api.Field = { path, kind, value };
    const k = keyOf(path);
    setDoc({
      ...doc,
      fields: [...doc.fields, newField],
    });
    setEdits((p) => ({ ...p, [k]: value }));
    toast.success(t("editor.fieldAdded", { name: path.join(" › ") }));
  };

  const handleApplyBulk = (modifier: (field: api.Field) => unknown) => {
    const newEdits = { ...edits };
    let appliedCount = 0;
    for (const f of allFiltered) {
      const k = keyOf(f.path);
      const updated = modifier(f);
      if (updated !== f.value) {
        newEdits[k] = updated;
        appliedCount++;
      } else {
        delete newEdits[k];
      }
    }
    setEdits(newEdits);
    toast.success(t("editor.bulkApplied", { count: appliedCount }));
  };

  const isSqlite = doc?.format === "sqlite";
  const rawChanged = tab === "raw" && rawText !== (doc?.rawText ?? "");
  const snapshotDiff = snapshot && file && snapshot.path === file.path && doc ? diffLocal(snapshot.fields, doc.fields) : [];
  const count = isSqlite
    ? Object.keys(sqlEdits).length
    : isBinary
    ? Object.keys(binEdits).length
    : tab === "raw"
    ? (rawChanged ? 1 : 0)
    : changes.length;

  const isRpg = useMemo(() => isRpgMakerSave(doc?.fields ?? []), [doc]);

  const isFromSoftware = useMemo(() => {
    if (!file) return false;
    const lower = file.path.toLowerCase();
    return lower.endsWith(".sl2") || lower.endsWith(".sl3") || lower.endsWith(".co2") || game?.engine === "fromsoftware";
  }, [file, game]);

  const layerNames = useMemo(() => (doc?.layers ?? []).map(api.layerName), [doc]);

  const inspectorKind: "fromsoftware" | "unreal" | "unity" | "godot" | null = useMemo(() => {
    if (!doc) return null;
    if (isFromSoftware) return "fromsoftware";
    if (doc.format === "gvas" || layerNames.includes("palworld") || layerNames.includes("palworld_oodle")) return "unreal";
    if (
      doc.format === "nrbf" ||
      layerNames.includes("unity_binary") ||
      layerNames.includes("unity_pipes") ||
      file?.path.toLowerCase().endsWith(".es3")
    ) {
      return "unity";
    }
    if (doc.format === "ini" && (game?.engine === "godot" || /\.(tres|cfg|gd)$/i.test(file?.path ?? ""))) {
      return "godot";
    }
    return null;
  }, [doc, isFromSoftware, layerNames, file, game]);

  const activeTab: Tab = isSqlite
    ? "sqlite"
    : isBinary
    ? (tab === "hex" ? "hex" : tab === "inspector" && inspectorKind ? "inspector" : "scanner")
    : (tab === "scanner" || tab === "hex" || tab === "sqlite"
        ? "quick"
        : tab === "rpgmaker" && !isRpg
        ? "quick"
        : tab === "inspector" && !inspectorKind
        ? "quick"
        : tab);

  const engineBadge = useMemo(() => {
    if (!doc) return "";
    if (doc.format === "sqlite") return "SQLite 3";
    if (doc.format.startsWith("game:")) return doc.format.slice(5);
    if (isFromSoftware) return "FromSoftware (.sl2)";
    if (layerNames.includes("palworld") || layerNames.includes("palworld_oodle")) return t("editor.engine.palworld");
    if (doc.format === "gvas") return t("editor.engine.gvas");
    if (doc.format === "nrbf") return t("editor.engine.nrbf");
    if (doc.format === "sol") return t("editor.engine.sol");
    if (doc.format === "renpy") return t("editor.engine.renpy");
    if (doc.format === "reg") return t("editor.engine.reg");
    if (doc.format === "dat1") return t("editor.engine.dat1");
    if (doc.format === "msgpack") return t("editor.engine.msgpack");
    if (doc.format === "bethesda") return t("editor.engine.bethesda");
    if (doc.format === "bnd4") return t("editor.engine.bnd4");
    if (doc.format === "nbt") return t("editor.engine.nbt");
    if (doc.format === "redengine") return t("editor.engine.redengine");
    if (doc.format === "aot2") return t("editor.engine.aot2");
    if (doc.format === "esf") return t("editor.engine.esf");
    if (doc.format === "reengine") return t("editor.engine.reengine");
    if (doc.format === "northlight") return t("editor.engine.northlight");
    if (doc.format === "gtasa_de") return t("editor.engine.gtasa_de");
    if (layerNames.includes("unity_binary")) return t("editor.engine.unityBinary");
    if (layerNames.includes("unity_pipes")) return "Unity Pipes";
    if (layerNames.includes("lzstring")) return t("editor.engine.rpgmaker");
    if (layerNames.includes("gzip") && layerNames.includes("base64")) return t("editor.engine.jsonGzip");
    if (layerNames.includes("base64")) return t("editor.engine.jsonB64");
    if (doc.format === "json") return t("editor.engine.json");
    if (doc.format === "ini") return t("editor.engine.ini");
    if (doc.format === "xml") return t("editor.engine.xml");
    return t("editor.engine.binary");
  }, [doc, layerNames, isFromSoftware, t]);

  /** Code collé modifié. Les champs passent par le backend pour tous les formats : il ré-encode avec les mêmes couches. */
  const encodePasted = async (): Promise<string> => {
    if (!doc) return "";
    return activeTab === "raw" ? api.encodeSaveCode(doc.layers, rawText) : api.editSaveCode(pastedCode, changes);
  };

  const handleCopyModifiedCode = async () => {
    if (!doc) return;
    try {
      await navigator.clipboard.writeText(await encodePasted());
      toast.success(t("editor.codeCopied"), { description: t("editor.codeCopiedDesc") });
    } catch (e) {
      toast.error(t("editor.saveFailed"), { description: errMsg(e) });
    }
  };

  const save = async (asCopy: boolean) => {
    if (!file || !doc || count === 0) return;
    setSaving(true);
    try {
      let dest: string | undefined;
      if (asCopy) {
        const picked = await api.pickSavePath(file.relative.split("/").pop() ?? "savegame.txt");
        if (!picked) return;
        dest = picked;
      } else if (game && settings.backupBeforeEdit && !(await backupGame(game, "avant-edition"))) {
        return;
      }

      if (isPastedCode) {
        const encoded = await encodePasted();
        if (dest) {
          await api.writeExport(dest, encoded);
          toast.success(t("editor.copySaved"), { description: dest });
        } else {
          await navigator.clipboard.writeText(encoded);
          toast.success(t("editor.codeCopied"), { description: t("editor.codeCopiedDesc") });
        }
        return;
      }

      if (isSqlite) {
        await api.sqliteApplyEdits(file.path, Object.values(sqlEdits), dest);
      } else if (isBinary) {
        await api.writeBinaryValues(file.path, Object.entries(binEdits).map(([o, e]) => ({ offset: Number(o), kind: e.kind, value: e.value })), dest);
      } else if (activeDecryptSpec) {
        if (activeTab === "raw") {
          await api.writeRawDecryptedSaveFile(file.path, activeDecryptSpec, rawText, dest);
        } else {
          await api.writeDecryptedSaveFile(file.path, activeDecryptSpec, changes, dest);
        }
      } else if (activeTab === "raw") {
        await api.writeRawSaveFile(file.path, rawText, dest);
      } else {
        await api.writeSaveFile(file.path, changes, dest);
      }
      toast.success(asCopy ? t("editor.copySaved") : t("editor.saved"), {
        description: asCopy ? dest : t("editor.savedDesc", { count, file: file.relative }),
      });
      if (!asCopy) await load(file);
    } catch (e) {
      toast.error(t("editor.saveFailed"), { description: errMsg(e) });
    } finally {
      setSaving(false);
    }
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
        if (file && doc && count > 0 && !saving) {
          e.preventDefault();
          void save(false);
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [file, doc, count, saving, activeDecryptSpec, activeTab, rawText, changes, binEdits, sqlEdits]);

  const pickBackup = async (id: string) => {
    setBackupId(id);
    setBackupDiff(null);
    if (!id || !game || !file) return;
    setComparing(true);
    try {
      setBackupDiff(await api.compareWithBackup(game, id, file.path));
    } catch (e) {
      toast.error(t("editor.compareFailed"), { description: errMsg(e) });
    } finally {
      setComparing(false);
    }
  };

  const row = (f: api.Field, label: string, isKey = false) => {
    const k = keyOf(f.path);
    const changed = k in edits && edits[k] !== f.value;
    return (
      <FieldRow
        key={k} field={f} label={label} current={k in edits ? edits[k] : f.value} changed={changed}
        isKey={isKey}
        onChange={(v) => setEdits((p) => ({ ...p, [k]: v }))}
        onReset={() => setEdits((p) => { const n = { ...p }; delete n[k]; return n; })}
      />
    );
  };

  // --- Étape 1 : choisir un jeu, un fichier ou coller un code ---
  if (!game && !standalone) {
    const editable = games.filter((g) => g.editableCount > 0);
    return (
      <div className="h-full overflow-y-auto pr-2">
        <div className="mb-6 flex flex-wrap items-center justify-between gap-3">
          <div className="mr-auto min-w-[200px]">
            <h1 className="font-display text-xl sm:text-2xl font-semibold">{t("editor.title")}</h1>
            <p className="text-xs sm:text-sm text-fg-muted">{t("editor.pickSubtitle")}</p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="glass" size="sm" onClick={() => setPasteCodeOpen(true)} className="gap-1.5">
              <Code size={15} /> {t("editor.pasteCode")}
            </Button>
            <Button variant="primary" size="sm" onClick={openFile}>
              <FolderOpen size={15} /> {t("editor.openFile")}
            </Button>
          </div>
        </div>
        <p className="mb-4 max-w-2xl text-sm text-fg-faint">
          {t("editor.formats")}
        </p>
        {editable.length > 0 && (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(240px,1fr))] gap-3">
            {editable.map((g) => (
              <button key={g.id} onClick={() => openEditor(g.id)} className="glass flex items-center gap-3 rounded-2xl p-3 text-left transition-colors hover:border-accent/50">
                <Cover name={g.name} steamAppId={g.steamAppId} engine={g.engine} className="h-12 w-12 shrink-0 rounded-xl [&_span]:text-lg" />
                <div className="min-w-0">
                  <p className="truncate text-sm font-semibold">{g.name}</p>
                  <p className="text-xs text-fg-muted">{t("editor.filesEditable", { count: g.editableCount })}</p>
                </div>
              </button>
            ))}
          </div>
        )}

        <PasteCodeDialog
          open={pasteCodeOpen}
          onOpenChange={setPasteCodeOpen}
          onCodeLoaded={handleCodeLoaded}
        />
      </div>
    );
  }

  const tabs: { id: Tab; label: string }[] = isSqlite
    ? [{ id: "sqlite", label: "SQLite" }]
    : isBinary
    ? [
        { id: "scanner", label: t("editor.tabScanner") },
        { id: "hex", label: t("editor.tabHex") },
        ...(inspectorKind ? [{ id: "inspector" as Tab, label: t("inspector.tabLabel") }] : []),
      ]
    : [
        { id: "quick", label: t("editor.tabQuick") },
        ...(inspectorKind ? [{ id: "inspector" as Tab, label: t("inspector.tabLabel") }] : []),
        ...(isRpg ? [{ id: "rpgmaker" as Tab, label: t("editor.tabRpgMaker") }] : []),
        { id: "fields", label: t("editor.tabFields") },
        { id: "raw", label: t("editor.tabRaw") },
        { id: "changes", label: `${t("editor.tabChanges")}${pending.length ? ` (${pending.length})` : ""}` },
      ];

  // --- Étape 2 : éditeur ---
  return (
    <div className="flex h-full flex-col">
      <header className="mb-4 flex flex-wrap items-center justify-between gap-2.5 sm:gap-3">
        <div className="flex items-center gap-2.5 sm:gap-3 mr-auto min-w-[180px]">
          {game ? (
            <Cover name={game.name} steamAppId={game.steamAppId} engine={game.engine} className="h-10 w-10 sm:h-11 sm:w-11 rounded-xl [&_span]:text-base shrink-0" />
          ) : (
            <div className="grid h-10 w-10 sm:h-11 sm:w-11 place-items-center rounded-xl bg-accent/15 text-accent-soft shrink-0">
              {isPastedCode ? <Code size={18} /> : <FileJson size={18} />}
            </div>
          )}
          <div className="min-w-0">
            <h1 className="truncate font-display text-lg sm:text-xl font-semibold">
              {game ? game.name : isPastedCode ? t("editor.pasteCodeTitle") : standalone?.relative}
            </h1>
            <button className="text-xs text-accent-soft hover:underline" onClick={game ? () => openEditor(null) : closeFile}>
              {game ? t("editor.changeGame") : t("editor.closeFile")}
            </button>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {(file && !isPastedCode ? file.path : game?.savePath) && (
            <Button
              variant="glass"
              size="sm"
              onClick={() => {
                const target = file && !isPastedCode ? file.path : game?.savePath;
                if (target) {
                  void api.openSaveFolder(target).catch((e) => toast.error(t("card.openFolderFailed"), { description: errMsg(e) }));
                }
              }}
              className="gap-1.5"
              title={t("editor.openExplorerTitle")}
            >
              <ExternalLink size={14} className="text-accent-soft" />
              <span className="hidden sm:inline">{t("editor.openExplorer")}</span>
            </Button>
          )}
          {file && !isPastedCode && (
            <Button
              variant={activeDecryptSpec ? "primary" : "glass"}
              size="sm"
              onClick={() => setDecryptOpen(true)}
              className="gap-1.5"
              title={t("decrypt.btnTitle")}
            >
              {activeDecryptSpec ? <LockOpen size={14} /> : <KeyRound size={14} className="text-accent-soft" />}
              <span className="hidden sm:inline">{t("decrypt.btn")}</span>
            </Button>
          )}
          <Button variant="glass" size="sm" onClick={() => setDiffWizardOpen(true)} className="gap-1.5" title={t("editor.diffWizard.title")}>
            <GitCompare size={14} className="text-accent-soft" /> <span className="hidden sm:inline">{t("editor.diffWizard.btn")}</span>
          </Button>
          <Button variant="glass" size="sm" onClick={() => setPasteCodeOpen(true)} className="gap-1.5">
            <Code size={14} /> <span className="hidden sm:inline">{t("editor.pasteCode")}</span>
          </Button>
          {game && (
            <Button variant="glass" size="sm" onClick={openFile}>
              <FolderOpen size={14} /> <span className="hidden sm:inline">{t("editor.openFile")}</span>
            </Button>
          )}
        </div>
        {!isBinary && activeTab === "fields" && (
          <div className="flex items-center gap-1.5">
            <div className="relative">
              <Search size={15} className="absolute left-3 top-1/2 -translate-y-1/2 text-fg-faint" />
              <input
                className="field-input w-64 pl-9"
                placeholder={searchExact ? "Valeur exacte…" : t("editor.searchPh")}
                value={rawQuery}
                onChange={(e) => setRawQuery(e.target.value)}
                aria-label={t("editor.searchAria")}
              />
            </div>
            <button
              type="button"
              onClick={() => setSearchExact((prev) => !prev)}
              className={cn(
                "flex h-9 items-center gap-1 rounded-xl border px-2.5 text-xs transition-colors",
                searchExact
                  ? "border-accent bg-accent/20 text-fg font-medium"
                  : "border-ink/10 text-fg-muted hover:bg-ink/[0.04] hover:text-fg"
              )}
              title="Basculer entre recherche textuelle et recherche de valeur exacte"
            >
              <Target size={13} className={searchExact ? "text-accent-soft" : "text-fg-faint"} />
              <span className="hidden sm:inline">Valeur</span>
            </button>
          </div>
        )}
      </header>

      <div className="flex min-h-0 flex-1 gap-4">
        {game && (
          <div className="glass flex w-72 shrink-0 flex-col overflow-hidden rounded-2xl">
            {/* Barre d'en-tête de la liste de fichiers */}
            <div className="flex items-center justify-between border-b border-ink/10 px-3 py-2 text-xs">
              {!isSelectionMode ? (
                <>
                  <span className="truncate font-medium text-fg-soft">
                    {fileQuery.trim()
                      ? `${filteredFiles.length} / ${files.length}`
                      : t("editor.filesEditable", { count: files.length })}
                  </span>
                  {files.length > 0 && (
                    <button
                      type="button"
                      onClick={() => setIsSelectionMode(true)}
                      className="flex items-center gap-1 rounded-md px-1.5 py-1 text-fg-muted transition-colors hover:bg-ink/[0.06] hover:text-fg"
                      title={t("editor.selectMode")}
                    >
                      <ListChecks size={13} className="text-accent-soft" />
                      <span>{t("editor.selectMode")}</span>
                    </button>
                  )}
                </>
              ) : (
                <div className="flex w-full items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={selectAllFiles}
                      className="text-fg-muted transition-colors hover:text-accent-soft"
                      title={t("editor.selectAllFiles")}
                    >
                      <CheckSquare size={14} />
                    </button>
                    <button
                      type="button"
                      onClick={deselectAllFiles}
                      className="text-fg-muted transition-colors hover:text-fg"
                      title={t("editor.deselectAllFiles")}
                    >
                      <Square size={14} />
                    </button>
                    <span className="font-medium text-accent-soft">
                      {selectedFilePaths.size} / {files.length}
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => {
                      setIsSelectionMode(false);
                      setSelectedFilePaths(new Set());
                    }}
                    className="text-xs text-fg-muted transition-colors hover:text-fg"
                  >
                    {t("common.cancel")}
                  </button>
                </div>
              )}
            </div>

            {files.length > 0 && (
              <div className="space-y-1.5 border-b border-ink/10 px-2.5 py-2 bg-well/40">
                <div className="relative flex items-center">
                  <Search size={13} className="pointer-events-none absolute left-2.5 text-fg-faint" />
                  <input
                    value={fileQuery}
                    onChange={(e) => setFileQuery(e.target.value)}
                    placeholder={t("editor.filesFilterPh")}
                    className="w-full rounded-lg border border-ink/10 bg-surface/60 pl-7 pr-6 py-1 text-xs outline-none focus:border-accent/50"
                  />
                  {fileQuery && (
                    <button
                      type="button"
                      onClick={() => setFileQuery("")}
                      className="absolute right-1.5 rounded p-0.5 text-fg-faint hover:text-fg"
                      aria-label={t("common.close")}
                    >
                      <X size={12} />
                    </button>
                  )}
                </div>
                <div className="flex items-center gap-1.5">
                  <ArrowUpDown size={12} className="shrink-0 text-fg-faint" />
                  <select
                    value={fileSort}
                    onChange={(e) => handleFileSortChange(e.target.value as "nameAsc" | "nameDesc" | "dateDesc" | "dateAsc" | "sizeDesc")}
                    className="w-full rounded-lg border border-ink/10 bg-surface/60 px-2 py-1 text-[11px] text-fg-soft outline-none focus:border-accent/50 cursor-pointer"
                    aria-label={t("editor.sortNameAsc")}
                  >
                    <option value="nameAsc">{t("editor.sortNameAsc")}</option>
                    <option value="nameDesc">{t("editor.sortNameDesc")}</option>
                    <option value="dateDesc">{t("editor.sortDateDesc")}</option>
                    <option value="dateAsc">{t("editor.sortDateAsc")}</option>
                    <option value="sizeDesc">{t("editor.sortSizeDesc")}</option>
                  </select>
                </div>
              </div>
            )}

            {/* Liste scrollable des fichiers */}
            <div className="flex-1 space-y-1 overflow-y-auto p-2">
              {filteredFiles.map((f) => {
                const isSelected = selectedFilePaths.has(f.path);
                const isActive = file?.path === f.path;
                const modTitle = f.modified ? `${f.relative}\n${formatDateTime(f.modified)}` : f.relative;

                if (isSelectionMode) {
                  return (
                    <div
                      key={f.path}
                      onClick={() => toggleSelectFile(f.path)}
                      className={cn(
                        "flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-2 text-left text-sm transition-colors",
                        isSelected
                          ? "border border-accent/30 bg-accent/15 text-fg"
                          : "border border-transparent text-fg-soft hover:bg-ink/[0.06]"
                      )}
                    >
                      <input
                        type="checkbox"
                        checked={isSelected}
                        onChange={() => {}}
                        className="pointer-events-none shrink-0 rounded border-ink/20 text-accent focus:ring-accent"
                      />
                      <FileJson size={14} className="shrink-0 text-accent-soft" />
                      <span className="min-w-0 flex-1 truncate font-mono text-xs" title={modTitle}>
                        {f.relative}
                      </span>
                      <span className="shrink-0 text-[10px] text-fg-faint">{formatBytes(f.sizeBytes)}</span>
                    </div>
                  );
                }

                return (
                  <div
                    key={f.path}
                    className={cn(
                      "group flex w-full items-center gap-1.5 rounded-xl px-2.5 py-1.5 text-left text-sm transition-colors",
                      isActive ? "bg-accent/15 text-fg font-medium" : "text-fg-soft hover:bg-ink/[0.06]"
                    )}
                  >
                    <button
                      type="button"
                      onClick={() => void select(f)}
                      className="flex min-w-0 flex-1 items-center gap-2 text-left py-0.5"
                    >
                      <FileJson size={14} className="shrink-0 text-accent-soft" />
                      <div className="min-w-0 flex-1">
                        <span className="block truncate font-mono text-xs" title={modTitle}>
                          {f.relative}
                        </span>
                        {(fileSort === "dateDesc" || fileSort === "dateAsc") && f.modified !== null && (
                          <span className="block truncate text-[10px] text-fg-faint">
                            {formatDateTime(f.modified)}
                          </span>
                        )}
                      </div>
                      <span className="shrink-0 text-[11px] text-fg-faint">{formatBytes(f.sizeBytes)}</span>
                    </button>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        handleSingleDelete(f);
                      }}
                      className="shrink-0 rounded p-1 text-fg-muted opacity-0 transition-all hover:bg-rose-500/10 hover:text-rose-500 group-hover:opacity-100"
                      title={t("editor.deleteSinglePrompt")}
                      aria-label={t("editor.deleteSinglePrompt")}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                );
              })}
              {files.length === 0 && <p className="p-3 text-sm text-fg-muted">{t("editor.noEditable")}</p>}
              {files.length > 0 && filteredFiles.length === 0 && (
                <p className="p-3 text-xs text-fg-muted">{t("editor.filesNoMatch")}</p>
              )}
            </div>

            {/* Barre d'action en bas si mode sélection actif */}
            {isSelectionMode && (
              <div className="border-t border-ink/10 bg-well/50 p-2">
                <Button
                  variant="danger"
                  size="sm"
                  className="w-full text-xs"
                  disabled={selectedFilePaths.size === 0}
                  onClick={handleOpenBulkDelete}
                >
                  <Trash2 size={13} />
                  <span>{t("editor.deleteSelected", { count: selectedFilePaths.size })}</span>
                </Button>
              </div>
            )}
          </div>
        )}

        <div className="glass flex min-w-0 flex-1 flex-col overflow-hidden rounded-2xl">
          {!doc || !file ? (
            <p className="m-auto text-sm text-fg-muted">{game ? t("editor.selectLeft") : t("common.loading")}</p>
          ) : (
            <>
              <div className="flex items-center gap-3 border-b border-ink/10 px-3 py-2">
                <div className="flex gap-1">
                  {tabs.map((tabItem) => (
                    <button key={tabItem.id} onClick={() => setTab(tabItem.id)} className={cn("rounded-lg px-3 py-1.5 text-sm transition-colors", activeTab === tabItem.id ? "bg-accent/20 text-fg" : "text-fg-muted hover:text-fg")}>
                      {tabItem.label}
                    </button>
                  ))}
                </div>
                <span className="ml-auto flex items-center gap-2">
                  {(activeDecryptSpec || layerNames.includes("koei_aot2") || layerNames.includes("guigu_cache")) && (
                    <span className="inline-flex items-center gap-1 rounded-full border border-accent/35 bg-accent/15 px-2.5 py-0.5 text-[11px] font-medium text-accent-soft">
                      <LockOpen size={11} />
                      {t("decrypt.activeBadge", {
                        algo: activeDecryptSpec
                          ? activeDecryptSpec.algorithm.toUpperCase()
                          : layerNames.includes("koei_aot2")
                          ? "KOEI AOT2 LCG"
                          : "GUIGU CACHE",
                      })}
                    </span>
                  )}
                  <span className="rounded-full border border-ink/10 bg-well px-2.5 py-1 text-[11px] font-medium text-fg-soft" title={t("editor.layersTitle")}>
                    {engineBadge}
                    {layerNames.length > 0 && ` (${layerNames.map((l) => LAYER_LABEL[l] ?? l).join(" › ")})`}
                  </span>
                </span>
                {!isPastedCode && (
                  <Button variant="ghost" size="icon" onClick={() => void load(file)} title={t("editor.reload")} aria-label={t("editor.reload")}>
                    <RefreshCw size={15} />
                  </Button>
                )}
              </div>

              <div className="flex items-start gap-2 border-b border-ink/10 bg-amber-400/10 px-4 py-2 text-xs text-amber-800 dark:bg-amber-400/5 dark:text-amber-200/90">
                <AlertTriangle size={14} className="mt-0.5 shrink-0" />
                <span>
                  {[
                    !isPastedCode && t("editor.warnClose"),
                    doc.note,
                    layerNames.includes("palworld_oodle") && t("editor.warnOodle"),
                    doc.partial && t("editor.warnPartial"),
                    doc.truncated && t("editor.warnTruncated", { count: doc.fields.length }),
                  ].filter(Boolean).join(" ")}
                </span>
              </div>

              {isBinary && !isPastedCode && !activeDecryptSpec && !layerNames.includes("koei_aot2") && !layerNames.includes("guigu_cache") && (
                <div className="flex flex-wrap items-center justify-between gap-3 border-b border-accent/25 bg-accent/10 px-4 py-2.5 text-xs text-fg">
                  <div className="flex items-start gap-2.5 min-w-0 flex-1">
                    <KeyRound size={16} className="mt-0.5 shrink-0 text-accent-soft" />
                    <div>
                      <p className="font-semibold text-accent-soft">{t("decrypt.binaryBannerTitle")}</p>
                      <p className="mt-0.5 text-fg-muted">{t("decrypt.binaryBannerDesc")}</p>
                    </div>
                  </div>
                  <Button variant="primary" size="sm" onClick={() => setDecryptOpen(true)} className="shrink-0 gap-1.5 text-xs">
                    <KeyRound size={13} />
                    <span>{t("decrypt.btn")}</span>
                  </Button>
                </div>
              )}

              {isFromSoftware && (
                <div className="flex items-center justify-between gap-3 border-b border-accent/20 bg-accent/10 px-4 py-2.5 text-xs text-fg">
                  <div className="flex items-start gap-2 min-w-0">
                    <ShieldCheck size={16} className="mt-0.5 shrink-0 text-accent-soft" />
                    <div>
                      <p className="font-semibold text-accent-soft">{t("editor.fromsoftware.title")}</p>
                      <p className="mt-0.5 text-fg-muted">{t("editor.fromsoftware.desc")}</p>
                    </div>
                  </div>
                  {game && (
                    <Button
                      variant="glass"
                      size="sm"
                      className="shrink-0 gap-1.5 text-xs"
                      onClick={() => void api.openSaveFolder(game.savePath)}
                    >
                      <FolderOpen size={13} />
                      <span>{t("editor.fromsoftware.openFolder")}</span>
                    </Button>
                  )}
                </div>
              )}

              <div className="flex-1 overflow-y-auto p-3">
                {activeTab === "quick" && (
                  <QuickFieldEditor
                    key={file.path}
                    fields={doc.fields}
                    edits={edits}
                    onEdit={(p, v) => setEdits((prev) => ({ ...prev, [keyOf(p)]: v }))}
                    onBulkEdit={(updates) => setEdits((prev) => ({ ...prev, ...updates }))}
                    onSwitchToFields={() => setTab("fields")}
                  />
                )}

                {activeTab === "sqlite" && (
                  <Suspense fallback={<p className="m-auto text-sm text-fg-muted">{t("common.loading")}</p>}>
                    <SqliteInspector key={file.path} path={file.path} edits={sqlEdits} onEdits={setSqlEdits} />
                  </Suspense>
                )}

                {activeTab === "inspector" && inspectorKind && (
                  <Suspense fallback={<p className="m-auto text-sm text-fg-muted">{t("common.loading")}</p>}>
                    {inspectorKind === "unreal" && (
                      <UnrealGvasInspector
                        doc={doc}
                        edits={edits}
                        onEdit={(p, v) => setEdits((prev) => ({ ...prev, [keyOf(p)]: v }))}
                        onReset={(p) => setEdits((prev) => { const n = { ...prev }; delete n[keyOf(p)]; return n; })}
                      />
                    )}
                    {inspectorKind === "unity" && (
                      <UnityEs3Inspector
                        doc={doc}
                        edits={edits}
                        onEdit={(p, v) => setEdits((prev) => ({ ...prev, [keyOf(p)]: v }))}
                        onReset={(p) => setEdits((prev) => { const n = { ...prev }; delete n[keyOf(p)]; return n; })}
                      />
                    )}
                    {inspectorKind === "godot" && (
                      <GodotInspector
                        doc={doc}
                        edits={edits}
                        onEdit={(p, v) => setEdits((prev) => ({ ...prev, [keyOf(p)]: v }))}
                        onReset={(p) => setEdits((prev) => { const n = { ...prev }; delete n[keyOf(p)]; return n; })}
                      />
                    )}
                    {inspectorKind === "fromsoftware" && (
                      <FromSoftInspector path={file.path} onRepaired={() => void load(file)} />
                    )}
                  </Suspense>
                )}

                {activeTab === "rpgmaker" && (
                  <Suspense fallback={<p className="m-auto text-sm text-fg-muted">{t("common.loading")}</p>}>
                    <RpgMakerInspector
                      key={file.path}
                      fields={doc.fields}
                      edits={edits}
                      onEdit={(p, v) => setEdits((prev) => ({ ...prev, [keyOf(p)]: v }))}
                      onBulkEdit={(updates) => setEdits((prev) => ({ ...prev, ...updates }))}
                    />
                  </Suspense>
                )}

                {activeTab === "scanner" && (
                  <Suspense fallback={<p className="m-auto text-sm text-fg-muted">{t("common.loading")}</p>}>
                    <BinaryScanner key={file.path} path={file.path} edits={binEdits} onEdits={setBinEdits} />
                  </Suspense>
                )}

                {activeTab === "hex" && (
                  <Suspense fallback={<p className="m-auto text-sm text-fg-muted">{t("common.loading")}</p>}>
                    <HexInspector key={file.path} path={file.path} game={game} backups={backups} />
                  </Suspense>
                )}

                {activeTab === "raw" && (
                  <Suspense fallback={<p className="m-auto text-sm text-fg-muted">{t("common.loading")}</p>}>
                    <RawTextEditor
                      key={file.path}
                      format={doc.format}
                      initialText={doc.rawText ?? ""}
                      value={rawText}
                      onChange={setRawText}
                    />
                  </Suspense>
                )}

                {activeTab === "changes" && (
                  <ChangesPanel
                    pending={pending}
                    onRevert={(k) => setEdits((p) => { const n = { ...p }; delete n[k]; return n; })}
                    onRevertAll={() => resetEditsHistory()}
                    snapshotTaken={!!snapshot && snapshot.path === file.path}
                    snapshotDiff={snapshotDiff}
                    onSnapshot={() => { setSnapshot({ path: file.path, fields: doc.fields }); toast.success(t("editor.snapshotTaken"), { description: t("editor.snapshotDesc") }); }}
                    onReload={() => void load(file)}
                    backups={backups}
                    canCompareBackups={!!game}
                    backupId={backupId}
                    onPickBackup={(id) => void pickBackup(id)}
                    backupDiff={backupDiff}
                    comparing={comparing}
                  />
                )}

                {activeTab === "fields" && (
                  <>
                    <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-1.5">
                        {(
                          [
                            { id: "all", label: `${t("editor.filterAll")} (${counts.all})` },
                            { id: "number", label: `${t("editor.filterNumbers")} (${counts.number})` },
                            { id: "string", label: `${t("editor.filterStrings")} (${counts.string})` },
                            { id: "boolean", label: `${t("editor.filterBooleans")} (${counts.boolean})` },
                            { id: "modified", label: `${t("editor.filterModified")}${pending.length ? ` (${pending.length})` : ""}` },
                          ] as const
                        ).map((pill) => (
                          <button
                            key={pill.id}
                            onClick={() => setFilterKind(pill.id)}
                            className={cn(
                              "rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors",
                              filterKind === pill.id
                                ? "border-accent bg-accent/20 text-fg"
                                : "border-ink/10 text-fg-muted hover:bg-ink/[0.04] hover:text-fg"
                            )}
                          >
                            {pill.label}
                          </button>
                        ))}
                      </div>

                      <Button
                        variant="glass"
                        size="sm"
                        onClick={() => setAddFieldOpen(true)}
                        title={t("editor.addFieldTitle")}
                      >
                        <Plus size={14} className="text-accent-soft" />
                        {t("editor.addField")}
                      </Button>
                    </div>

                    <BulkActionsBar filteredFields={allFiltered} onApplyBulk={handleApplyBulk} />

                    {keyFields.length > 0 && filterKind === "all" && (
                      <section className="mb-4 rounded-xl border border-accent/30 bg-accent/[0.06] p-2">
                        <h3 className="mb-1 flex items-center gap-2 px-2 pt-1 font-display text-sm font-semibold">
                          <Sparkles size={14} className="text-accent-soft" /> {t("editor.keyValues")}
                        </h3>
                        {keyFields.map((f) => row(f, f.path.join(" › "), true))}
                      </section>
                    )}

                    {groups.map(([name, fields]) => (
                      <FieldGroup
                        key={name}
                        name={name}
                        fields={fields}
                        defaultOpen={doc.fields.length <= 200 || !!query || filterKind !== "all"}
                        renderRow={(f) => row(f, labelOf(f), false)}
                      />
                    ))}

                    {keyFields.length === 0 && groups.length === 0 && (
                      <p className="p-6 text-center text-sm text-fg-muted">{t("editor.noMatch")}</p>
                    )}
                  </>
                )}
              </div>

              <div className="flex items-center justify-between gap-3 border-t border-ink/10 bg-well px-4 py-3">
                <div className="flex items-center gap-2">
                  <span className="text-sm text-fg-muted">
                    {count === 0 ? t("editor.noChanges") : t("editor.pending", { count })}
                  </span>
                  {!isBinary && !isSqlite && (
                    <div className="flex items-center gap-1 ml-2">
                      <Button
                        variant="ghost"
                        size="icon"
                        className="h-7 w-7"
                        disabled={undoStack.length === 0}
                        onClick={handleUndoStep}
                        title={`${t("editor.undoStep")} (Ctrl+Z)`}
                        aria-label={t("editor.undoStep")}
                      >
                        <Undo2 size={14} />
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon"
                        className="h-7 w-7"
                        disabled={redoStack.length === 0}
                        onClick={handleRedoStep}
                        title={`${t("editor.redoStep")} (Ctrl+Y)`}
                        aria-label={t("editor.redoStep")}
                      >
                        <Redo2 size={14} />
                      </Button>
                    </div>
                  )}
                </div>
                <div className="flex gap-2">
                  <Button
                    variant="ghost"
                    disabled={count === 0}
                    onClick={() => {
                      resetEditsHistory();
                      setBinEdits({});
                      setSqlEdits({});
                      if (doc.rawText !== undefined) setRawText(doc.rawText);
                    }}
                  >
                    {t("editor.undo")}
                  </Button>
                  {isPastedCode ? (
                    <>
                      <Button variant="glass" onClick={() => void save(true)} title={t("editor.saveAsTitle")}>
                        <SaveAll size={16} /> {t("editor.saveAs")}
                      </Button>
                      <Button variant="primary" onClick={() => void handleCopyModifiedCode()} className="gap-1.5" title={t("editor.copyCodeTitle")}>
                        <Copy size={16} /> {t("editor.copyCode")}
                      </Button>
                    </>
                  ) : (
                    <>
                      <Button variant="glass" disabled={count === 0 || saving} onClick={() => void save(true)} title={t("editor.saveAsTitle")}>
                        <SaveAll size={16} /> {t("editor.saveAs")}
                      </Button>
                      <Button variant="primary" disabled={count === 0 || saving} onClick={() => void save(false)}>
                        <Save size={16} /> {saving ? t("editor.saving") : t("editor.save")}
                      </Button>
                    </>
                  )}
                </div>
              </div>
            </>
          )}
        </div>
      </div>

      {doc && (
        <AddFieldDialog
          open={addFieldOpen}
          onOpenChange={setAddFieldOpen}
          format={doc.format}
          existingSections={existingSections}
          onAdd={handleAddField}
        />
      )}

      <PasteCodeDialog
        open={pasteCodeOpen}
        onOpenChange={setPasteCodeOpen}
        onCodeLoaded={handleCodeLoaded}
      />

      <DeleteFilesDialog
        game={game}
        files={filesToDelete}
        open={deleteFilesOpen}
        onClose={() => setDeleteFilesOpen(false)}
        onDeleted={handleFilesDeleted}
      />

      <Suspense fallback={null}>
        <DecryptDialog
          open={decryptOpen}
          onOpenChange={setDecryptOpen}
          filePath={file && !isPastedCode ? file.path : null}
          fileName={file?.relative ?? ""}
          gameId={game?.id ?? null}
          initialSpec={activeDecryptSpec}
          onUnlocked={handleUnlockedDoc}
        />
        <DiffWizardDialog
          open={diffWizardOpen}
          onOpenChange={setDiffWizardOpen}
          currentFile={file}
          currentGame={game}
          availableFiles={files}
          backups={backups}
          onApplyChangeToEditor={(path, value) => {
            setEdits((prev) => ({ ...prev, [keyOf(path)]: value }));
          }}
        />
      </Suspense>
    </div>
  );
}
