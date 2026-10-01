import { useCallback, useEffect, useMemo, useState } from "react";
import { AlertTriangle, Code, Copy, FileJson, FolderOpen, Plus, RefreshCw, Save, SaveAll, Search, Sparkles } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { useApp } from "@/lib/store";
import { cn, errMsg } from "@/lib/utils";
import { formatBytes, tr, useI18n } from "@/lib/i18n";
import { Button } from "@/components/ui/button";
import { Cover } from "@/components/GameCard";
import { FieldRow } from "@/components/editor/FieldRow";
import { ChangesPanel, type PendingChange } from "@/components/editor/ChangesPanel";
import { BinaryScanner, type BinEdit } from "@/components/editor/BinaryScanner";
import { HexInspector } from "@/components/editor/HexInspector";
import { RawTextEditor } from "@/components/editor/RawTextEditor";
import { AddFieldDialog } from "@/components/editor/AddFieldDialog";
import { PasteCodeDialog } from "@/components/editor/PasteCodeDialog";
import { BulkActionsBar } from "@/components/editor/BulkActionsBar";

const keyOf = (path: string[]) => JSON.stringify(path);
const KEY_RE = /gold|money|cash|coin|credit|argent|gem|health|\bhp\b|mana|level|niveau|\bxp\b|exp|score|souls|currency|points?/i;
const LAYER_LABEL: Record<string, string> = { gzip: "GZIP", zlib: "ZLIB", base64: "Base64", lzstring: "LZString", unity_binary: "Unity Binary", unity_pipes: "Unity Pipes" };
type Tab = "fields" | "raw" | "changes" | "scanner" | "hex";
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
  const { games, editorGameId, openEditor, settings, backupGame } = useApp();
  const { t } = useI18n();
  const game = games.find((g) => g.id === editorGameId) ?? null;

  const [standalone, setStandalone] = useState<api.EditableFile | null>(null);
  const [isPastedCode, setIsPastedCode] = useState(false);
  const [pasteCodeOpen, setPasteCodeOpen] = useState(false);
  const [files, setFiles] = useState<api.EditableFile[]>([]);
  const [file, setFile] = useState<api.EditableFile | null>(null);
  const [doc, setDoc] = useState<api.SaveDocument | null>(null);
  const [rawText, setRawText] = useState("");
  const [edits, setEdits] = useState<Record<string, unknown>>({});
  const [binEdits, setBinEdits] = useState<Record<number, BinEdit>>({});
  const [tab, setTab] = useState<Tab>("fields");
  const [filterKind, setFilterKind] = useState<FilterKind>("all");
  const [addFieldOpen, setAddFieldOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [saving, setSaving] = useState(false);
  const [snapshot, setSnapshot] = useState<{ path: string; fields: api.Field[] } | null>(null);
  const [backups, setBackups] = useState<api.BackupInfo[]>([]);
  const [backupId, setBackupId] = useState("");
  const [backupDiff, setBackupDiff] = useState<api.FieldDiff[] | null>(null);
  const [comparing, setComparing] = useState(false);

  const load = useCallback(async (f: api.EditableFile) => {
    try {
      const d = await api.readSaveFile(f.path);
      setDoc(d);
      setRawText(d.rawText ?? "");
      setEdits({});
      setBinEdits({});
      return d;
    } catch (e) {
      setDoc(null);
      setRawText("");
      toast.error(tr("editor.unreadable"), { description: errMsg(e) });
      return null;
    }
  }, []);

  const select = useCallback(async (f: api.EditableFile) => {
    setFile(f); setQuery(""); setBackupId(""); setBackupDiff(null); setSnapshot(null); setFilterKind("all");
    const d = await load(f);
    if (d) setTab(d.format === "binary" ? "scanner" : "fields");
  }, [load]);

  // Changement de jeu : on repart de zéro et on liste ses fichiers.
  useEffect(() => {
    setFile(null); setDoc(null); setRawText(""); setEdits({}); setBinEdits({}); setFiles([]); setIsPastedCode(false);
    if (!game) return;
    setStandalone(null);
    api.listEditableFiles(game.savePath).then(setFiles).catch((e) => toast.error(tr("editor.readFailed"), { description: errMsg(e) }));
  }, [game]);

  // Fichier ouvert hors jeu
  useEffect(() => {
    if (standalone && !isPastedCode) void select(standalone);
  }, [standalone, isPastedCode, select]);

  // Liste des backups pour la comparaison
  useEffect(() => {
    if (game && tab === "changes") api.listBackups(game.id).then(setBackups).catch(() => setBackups([]));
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
    setTab(loadedDoc.format === "binary" ? "scanner" : "fields");
  };

  const closeFile = () => {
    setStandalone(null);
    setFile(null);
    setDoc(null);
    setRawText("");
    setIsPastedCode(false);
    openEditor(null);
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
      if (q && !`${f.path.join(" ")} ${String(f.value)}`.toLowerCase().includes(q)) {
        return false;
      }
      if (filterKind === "number") return f.kind === "number";
      if (filterKind === "string") return f.kind === "string";
      if (filterKind === "boolean") return f.kind === "boolean";
      if (filterKind === "modified") {
        const k = keyOf(f.path);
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
      g.set(name, [...(g.get(name) ?? []), f]);
    }
    return {
      keyFields: key,
      groups: [...g.entries()],
      allFiltered: filtered,
      counts: { all: allFields.length, number: numbers, string: strings, boolean: booleans },
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [doc, query, filterKind, edits, t]);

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

  const rawChanged = tab === "raw" && rawText !== (doc?.rawText ?? "");
  const snapshotDiff = snapshot && file && snapshot.path === file.path && doc ? diffLocal(snapshot.fields, doc.fields) : [];
  const count = isBinary
    ? Object.keys(binEdits).length
    : tab === "raw"
    ? (rawChanged ? 1 : 0)
    : changes.length;

  const activeTab: Tab = isBinary
    ? (tab === "hex" ? "hex" : "scanner")
    : (tab === "scanner" || tab === "hex" ? "fields" : tab);

  const engineBadge = useMemo(() => {
    if (!doc) return "";
    if (doc.format === "gvas") return t("editor.engine.gvas");
    if (doc.format === "nrbf") return t("editor.engine.nrbf");
    if (doc.format === "sol") return t("editor.engine.sol");
    if (doc.format === "renpy") return t("editor.engine.renpy");
    if (doc.format === "sqlite") return t("editor.engine.sqlite");
    if (doc.format === "reg") return t("editor.engine.reg");
    if (doc.layers.includes("unity_binary")) return t("editor.engine.unityBinary");
    if (doc.layers.includes("unity_pipes")) return "Unity Pipes";
    if (doc.layers.includes("lzstring")) return t("editor.engine.rpgmaker");
    if (doc.layers.includes("gzip") && doc.layers.includes("base64")) return t("editor.engine.jsonGzip");
    if (doc.layers.includes("base64")) return t("editor.engine.jsonB64");
    if (doc.format === "json") return t("editor.engine.json");
    if (doc.format === "ini") return t("editor.engine.ini");
    return t("editor.engine.binary");
  }, [doc, t]);

  const handleCopyModifiedCode = async () => {
    if (!doc) return;
    try {
      let contentToEncode = "";
      if (activeTab === "raw") {
        contentToEncode = rawText;
      } else if (doc.format === "json") {
        let obj: Record<string, unknown> = {};
        if (doc.rawText) {
          try {
            obj = JSON.parse(doc.rawText) as Record<string, unknown>;
          } catch {
            obj = {};
          }
        }
        for (const f of doc.fields) {
          const k = keyOf(f.path);
          const val = k in edits ? edits[k] : f.value;
          let cur: Record<string, unknown> = obj;
          for (let i = 0; i < f.path.length; i++) {
            const seg = f.path[i];
            if (i === f.path.length - 1) {
              cur[seg] = val;
            } else {
              if (!cur[seg] || typeof cur[seg] !== "object") {
                cur[seg] = {};
              }
              cur = cur[seg] as Record<string, unknown>;
            }
          }
        }
        contentToEncode = JSON.stringify(obj, null, 2);
      } else {
        contentToEncode = rawText || (doc.rawText ?? "");
      }

      const encoded = await api.encodeSaveCode(doc.layers, contentToEncode);
      await navigator.clipboard.writeText(encoded);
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
        let contentToEncode = rawText || (doc.rawText ?? "");
        if (doc.format === "json" && activeTab !== "raw") {
          let obj: Record<string, unknown> = {};
          if (doc.rawText) {
            try {
              obj = JSON.parse(doc.rawText) as Record<string, unknown>;
            } catch {
              obj = {};
            }
          }
          for (const f of doc.fields) {
            const k = keyOf(f.path);
            const val = k in edits ? edits[k] : f.value;
            let cur: Record<string, unknown> = obj;
            for (let i = 0; i < f.path.length; i++) {
              const seg = f.path[i];
              if (i === f.path.length - 1) {
                cur[seg] = val;
              } else {
                if (!cur[seg] || typeof cur[seg] !== "object") cur[seg] = {};
                cur = cur[seg] as Record<string, unknown>;
              }
            }
          }
          contentToEncode = JSON.stringify(obj, null, 2);
        }
        const encoded = await api.encodeSaveCode(doc.layers, contentToEncode);
        if (dest) {
          await api.writeRawSaveFile(dest, encoded);
          toast.success(t("editor.copySaved"), { description: dest });
        } else {
          await navigator.clipboard.writeText(encoded);
          toast.success(t("editor.codeCopied"), { description: t("editor.codeCopiedDesc") });
        }
        return;
      }

      if (isBinary) {
        await api.writeBinaryValues(file.path, Object.entries(binEdits).map(([o, e]) => ({ offset: Number(o), kind: e.kind, value: e.value })), dest);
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
        <div className="mb-6 flex items-center gap-3">
          <div className="mr-auto">
            <h1 className="font-display text-2xl font-semibold">{t("editor.title")}</h1>
            <p className="text-sm text-fg-muted">{t("editor.pickSubtitle")}</p>
          </div>
          <div className="flex items-center gap-2">
            <Button variant="glass" onClick={() => setPasteCodeOpen(true)} className="gap-1.5">
              <Code size={16} /> {t("editor.pasteCode")}
            </Button>
            <Button variant="primary" onClick={openFile}>
              <FolderOpen size={16} /> {t("editor.openFile")}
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
                <Cover name={g.name} steamAppId={g.steamAppId} className="h-12 w-12 shrink-0 rounded-xl [&_span]:text-lg" />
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

  const tabs: { id: Tab; label: string }[] = isBinary
    ? [
        { id: "scanner", label: t("editor.tabScanner") },
        { id: "hex", label: t("editor.tabHex") },
      ]
    : [
        { id: "fields", label: t("editor.tabFields") },
        { id: "raw", label: t("editor.tabRaw") },
        { id: "changes", label: `${t("editor.tabChanges")}${pending.length ? ` (${pending.length})` : ""}` },
      ];

  // --- Étape 2 : éditeur ---
  return (
    <div className="flex h-full flex-col">
      <header className="mb-4 flex items-center gap-3">
        {game ? (
          <Cover name={game.name} steamAppId={game.steamAppId} className="h-11 w-11 rounded-xl [&_span]:text-base" />
        ) : (
          <div className="grid h-11 w-11 place-items-center rounded-xl bg-accent/15 text-accent-soft">
            {isPastedCode ? <Code size={20} /> : <FileJson size={20} />}
          </div>
        )}
        <div className="mr-auto min-w-0">
          <h1 className="truncate font-display text-xl font-semibold">
            {game ? game.name : isPastedCode ? t("editor.pasteCodeTitle") : standalone?.relative}
          </h1>
          <button className="text-xs text-accent-soft hover:underline" onClick={game ? () => openEditor(null) : closeFile}>
            {game ? t("editor.changeGame") : t("editor.closeFile")}
          </button>
        </div>
        <Button variant="glass" size="sm" onClick={() => setPasteCodeOpen(true)} className="gap-1.5">
          <Code size={15} /> {t("editor.pasteCode")}
        </Button>
        {game && <Button variant="glass" size="sm" onClick={openFile}><FolderOpen size={15} /> {t("editor.openFile")}</Button>}
        {!isBinary && activeTab === "fields" && (
          <div className="relative">
            <Search size={15} className="absolute left-3 top-1/2 -translate-y-1/2 text-fg-faint" />
            <input className="field-input w-64 pl-9" placeholder={t("editor.searchPh")} value={query} onChange={(e) => setQuery(e.target.value)} aria-label={t("editor.searchAria")} />
          </div>
        )}
      </header>

      <div className="flex min-h-0 flex-1 gap-4">
        {game && (
          <div className="glass w-64 shrink-0 space-y-1 overflow-y-auto rounded-2xl p-2">
            {files.map((f) => (
              <button key={f.path} onClick={() => void select(f)} className={cn("flex w-full items-center gap-2 rounded-xl px-3 py-2 text-left text-sm transition-colors", file?.path === f.path ? "bg-accent/15 text-fg" : "text-fg-soft hover:bg-ink/[0.06]")}>
                <FileJson size={15} className="shrink-0 text-accent-soft" />
                <span className="min-w-0 flex-1 truncate" title={f.relative}>{f.relative}</span>
                <span className="text-[11px] text-fg-faint">{formatBytes(f.sizeBytes)}</span>
              </button>
            ))}
            {files.length === 0 && <p className="p-3 text-sm text-fg-muted">{t("editor.noEditable")}</p>}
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
                <span className="ml-auto rounded-full border border-ink/10 bg-well px-2.5 py-1 text-[11px] font-medium text-fg-soft" title={t("editor.layersTitle")}>
                  {engineBadge}
                  {doc.layers.length > 0 && ` (${doc.layers.map((l) => LAYER_LABEL[l] ?? l).join(" › ")})`}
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
                    doc.format === "ini" && t("editor.warnIni"),
                    doc.truncated && t("editor.warnTruncated"),
                  ].filter(Boolean).join(" ")}
                </span>
              </div>

              <div className="flex-1 overflow-y-auto p-3">
                {activeTab === "scanner" && <BinaryScanner key={file.path} path={file.path} edits={binEdits} onEdits={setBinEdits} />}

                {activeTab === "hex" && <HexInspector key={file.path} path={file.path} />}

                {activeTab === "raw" && (
                  <RawTextEditor
                    key={file.path}
                    format={doc.format}
                    initialText={doc.rawText ?? ""}
                    value={rawText}
                    onChange={setRawText}
                  />
                )}

                {activeTab === "changes" && (
                  <ChangesPanel
                    pending={pending}
                    onRevert={(k) => setEdits((p) => { const n = { ...p }; delete n[k]; return n; })}
                    onRevertAll={() => setEdits({})}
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
                      <details key={name} open={doc.fields.length <= 200 || !!query || filterKind !== "all"} className="mb-2 rounded-xl border border-ink/10 bg-well">
                        <summary className="cursor-pointer select-none px-4 py-2.5 font-display text-sm font-semibold">
                          {name} <span className="ml-1 text-xs font-normal text-fg-faint">{fields.length}</span>
                        </summary>
                        <div className="px-2 pb-2">{fields.map((f) => row(f, labelOf(f), false))}</div>
                      </details>
                    ))}

                    {keyFields.length === 0 && groups.length === 0 && (
                      <p className="p-6 text-center text-sm text-fg-muted">{t("editor.noMatch")}</p>
                    )}
                  </>
                )}
              </div>

              <div className="flex items-center justify-between gap-3 border-t border-ink/10 bg-well px-4 py-3">
                <span className="text-sm text-fg-muted">
                  {count === 0 ? t("editor.noChanges") : t("editor.pending", { count })}
                </span>
                <div className="flex gap-2">
                  <Button
                    variant="ghost"
                    disabled={count === 0}
                    onClick={() => {
                      setEdits({});
                      setBinEdits({});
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
    </div>
  );
}
