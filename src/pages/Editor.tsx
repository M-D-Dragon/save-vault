import { useCallback, useEffect, useMemo, useState } from "react";
import { AlertTriangle, FileJson, FolderOpen, RefreshCw, Save, SaveAll, Search, Sparkles } from "lucide-react";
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

const keyOf = (path: string[]) => JSON.stringify(path);
const KEY_RE = /gold|money|cash|coin|credit|argent|gem|health|\bhp\b|mana|level|niveau|\bxp\b|exp|score|souls|currency|points?/i;
const LAYER_LABEL: Record<string, string> = { gzip: "GZIP", zlib: "ZLIB", base64: "Base64", lzstring: "LZString" };
type Tab = "fields" | "changes" | "scanner";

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
  const [files, setFiles] = useState<api.EditableFile[]>([]);
  const [file, setFile] = useState<api.EditableFile | null>(null);
  const [doc, setDoc] = useState<api.SaveDocument | null>(null);
  const [edits, setEdits] = useState<Record<string, unknown>>({});
  const [binEdits, setBinEdits] = useState<Record<number, BinEdit>>({});
  const [tab, setTab] = useState<Tab>("fields");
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
      setEdits({});
      setBinEdits({});
      return d;
    } catch (e) {
      setDoc(null);
      toast.error(tr("editor.unreadable"), { description: errMsg(e) });
      return null;
    }
  }, []);

  const select = useCallback(async (f: api.EditableFile) => {
    setFile(f); setQuery(""); setBackupId(""); setBackupDiff(null); setSnapshot(null);
    const d = await load(f);
    if (d) setTab(d.format === "binary" ? "scanner" : "fields");
  }, [load]);

  // Changement de jeu : on repart de zéro et on liste ses fichiers.
  useEffect(() => {
    setFile(null); setDoc(null); setEdits({}); setBinEdits({}); setFiles([]);
    if (!game) return;
    setStandalone(null);
    api.listEditableFiles(game.savePath).then(setFiles).catch((e) => toast.error(tr("editor.readFailed"), { description: errMsg(e) }));
  }, [game]);

  // Fichier ouvert hors jeu
  useEffect(() => {
    if (standalone) void select(standalone);
  }, [standalone, select]);

  // Liste des backups pour la comparaison
  useEffect(() => {
    if (game && tab === "changes") api.listBackups(game.id).then(setBackups).catch(() => setBackups([]));
  }, [game, tab, file]);

  const openFile = async () => {
    try {
      const p = await api.pickPath("file");
      if (!p) return;
      openEditor(null);
      setStandalone({ path: p, relative: p.split(/[\\/]/).pop() ?? p, format: "", sizeBytes: 0, modified: null });
    } catch (e) {
      toast.error(t("editor.openFailed"), { description: errMsg(e) });
    }
  };

  const closeFile = () => { setStandalone(null); setFile(null); setDoc(null); openEditor(null); };

  const labelOf = (f: api.Field) => (f.path.length > 1 ? f.path.slice(1).join(" › ") : f.path[0] || t("editor.rootValue"));
  const groupOf = (f: api.Field) => (f.path.length > 1 ? f.path[0] : doc?.format === "ini" ? f.path[0] || t("editor.general") : t("editor.general"));

  const { keyFields, groups } = useMemo(() => {
    const q = query.trim().toLowerCase();
    // La recherche porte sur le nom du champ ET sur sa valeur.
    const shown = (doc?.fields ?? []).filter((f) => !q || `${f.path.join(" ")} ${String(f.value)}`.toLowerCase().includes(q));
    const key = shown.filter((f) => f.kind === "number" && KEY_RE.test(f.path[f.path.length - 1] ?? "")).slice(0, 12);
    const keySet = new Set(key.map((f) => keyOf(f.path)));
    const g = new Map<string, api.Field[]>();
    for (const f of shown) {
      if (keySet.has(keyOf(f.path))) continue;
      const name = groupOf(f);
      g.set(name, [...(g.get(name) ?? []), f]);
    }
    return { keyFields: key, groups: [...g.entries()] };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [doc, query, t]);

  const changes: api.FieldChange[] = (doc?.fields ?? [])
    .filter((f) => keyOf(f.path) in edits && edits[keyOf(f.path)] !== f.value)
    .map((f) => ({ path: f.path, value: edits[keyOf(f.path)] }));

  const pending: PendingChange[] = (doc?.fields ?? [])
    .filter((f) => keyOf(f.path) in edits && edits[keyOf(f.path)] !== f.value)
    .map((f) => ({ key: keyOf(f.path), path: f.path, before: f.value, after: edits[keyOf(f.path)] }));

  const snapshotDiff = snapshot && file && snapshot.path === file.path && doc ? diffLocal(snapshot.fields, doc.fields) : [];
  const isBinary = doc?.format === "binary";
  const count = isBinary ? Object.keys(binEdits).length : changes.length;
  const activeTab: Tab = isBinary ? "scanner" : tab === "scanner" ? "fields" : tab;

  const save = async (asCopy: boolean) => {
    if (!file || !doc || count === 0) return;
    setSaving(true);
    try {
      let dest: string | undefined;
      if (asCopy) {
        const picked = await api.pickSavePath(file.relative.split("/").pop() ?? "save");
        if (!picked) return;
        dest = picked;
      } else if (game && settings.backupBeforeEdit && !(await backupGame(game, "avant-edition"))) {
        return;
      }
      if (isBinary) {
        await api.writeBinaryValues(file.path, Object.entries(binEdits).map(([o, e]) => ({ offset: Number(o), kind: e.kind, value: e.value })), dest);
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

  const row = (f: api.Field, label: string) => {
    const k = keyOf(f.path);
    const changed = k in edits && edits[k] !== f.value;
    return (
      <FieldRow
        key={k} field={f} label={label} current={k in edits ? edits[k] : f.value} changed={changed}
        onChange={(v) => setEdits((p) => ({ ...p, [k]: v }))}
        onReset={() => setEdits((p) => { const n = { ...p }; delete n[k]; return n; })}
      />
    );
  };

  // --- Étape 1 : choisir un jeu ou un fichier ---
  if (!game && !standalone) {
    const editable = games.filter((g) => g.editableCount > 0);
    return (
      <div className="h-full overflow-y-auto pr-2">
        <div className="mb-6 flex items-center gap-3">
          <div className="mr-auto">
            <h1 className="font-display text-2xl font-semibold">{t("editor.title")}</h1>
            <p className="text-sm text-fg-muted">{t("editor.pickSubtitle")}</p>
          </div>
          <Button variant="primary" onClick={openFile}><FolderOpen size={16} /> {t("editor.openFile")}</Button>
        </div>
        <p className="mb-4 max-w-2xl text-sm text-fg-faint">
          {t("editor.formats")}
        </p>
        {editable.length > 0 && (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(240px,1fr))] gap-3">
            {editable.map((g) => (
              <button key={g.id} onClick={() => openEditor(g.id)} className="glass flex items-center gap-3 rounded-2xl p-3 text-left transition-colors hover:border-accent/50">
                <Cover name={g.name} className="h-12 w-12 shrink-0 rounded-xl [&_span]:text-lg" />
                <div className="min-w-0">
                  <p className="truncate text-sm font-semibold">{g.name}</p>
                  <p className="text-xs text-fg-muted">{t("editor.filesEditable", { count: g.editableCount })}</p>
                </div>
              </button>
            ))}
          </div>
        )}
      </div>
    );
  }

  const tabs: { id: Tab; label: string }[] = isBinary
    ? [{ id: "scanner", label: t("editor.tabScanner") }]
    : [{ id: "fields", label: t("editor.tabFields") }, { id: "changes", label: `${t("editor.tabChanges")}${pending.length ? ` (${pending.length})` : ""}` }];

  // --- Étape 2 : éditeur ---
  return (
    <div className="flex h-full flex-col">
      <header className="mb-4 flex items-center gap-3">
        {game ? <Cover name={game.name} className="h-11 w-11 rounded-xl [&_span]:text-base" /> : <div className="grid h-11 w-11 place-items-center rounded-xl bg-accent/15 text-accent-soft"><FileJson size={20} /></div>}
        <div className="mr-auto min-w-0">
          <h1 className="truncate font-display text-xl font-semibold">{game ? game.name : standalone?.relative}</h1>
          <button className="text-xs text-accent-soft hover:underline" onClick={game ? () => openEditor(null) : closeFile}>
            {game ? t("editor.changeGame") : t("editor.closeFile")}
          </button>
        </div>
        {game && <Button variant="glass" size="sm" onClick={openFile}><FolderOpen size={15} /> {t("editor.openFile")}</Button>}
        {!isBinary && (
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
                  {tabs.map((t) => (
                    <button key={t.id} onClick={() => setTab(t.id)} className={cn("rounded-lg px-3 py-1.5 text-sm transition-colors", activeTab === t.id ? "bg-accent/20 text-fg" : "text-fg-muted hover:text-fg")}>
                      {t.label}
                    </button>
                  ))}
                </div>
                <span className="ml-auto rounded-full border border-ink/10 bg-well px-2.5 py-1 text-[11px] text-fg-soft" title={t("editor.layersTitle")}>
                  {[...doc.layers.map((l) => LAYER_LABEL[l] ?? l), doc.format.toUpperCase()].join(" › ")}
                </span>
                <Button variant="ghost" size="icon" onClick={() => void load(file)} title={t("editor.reload")} aria-label={t("editor.reload")}>
                  <RefreshCw size={15} />
                </Button>
              </div>

              <div className="flex items-start gap-2 border-b border-ink/10 bg-amber-400/10 px-4 py-2 text-xs text-amber-800 dark:bg-amber-400/5 dark:text-amber-200/90">
                <AlertTriangle size={14} className="mt-0.5 shrink-0" />
                <span>
                  {[t("editor.warnClose"), doc.format === "ini" && t("editor.warnIni"), doc.truncated && t("editor.warnTruncated")].filter(Boolean).join(" ")}
                </span>
              </div>

              <div className="flex-1 overflow-y-auto p-3">
                {activeTab === "scanner" && <BinaryScanner key={file.path} path={file.path} edits={binEdits} onEdits={setBinEdits} />}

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
                    {keyFields.length > 0 && (
                      <section className="mb-4 rounded-xl border border-accent/30 bg-accent/[0.06] p-2">
                        <h3 className="mb-1 flex items-center gap-2 px-2 pt-1 font-display text-sm font-semibold"><Sparkles size={14} className="text-accent-soft" /> {t("editor.keyValues")}</h3>
                        {keyFields.map((f) => row(f, f.path.join(" › ")))}
                      </section>
                    )}
                    {groups.map(([name, fields]) => (
                      <details key={name} open={doc.fields.length <= 200 || !!query} className="mb-2 rounded-xl border border-ink/10 bg-well">
                        <summary className="cursor-pointer select-none px-4 py-2.5 font-display text-sm font-semibold">
                          {name} <span className="ml-1 text-xs font-normal text-fg-faint">{fields.length}</span>
                        </summary>
                        <div className="px-2 pb-2">{fields.map((f) => row(f, labelOf(f)))}</div>
                      </details>
                    ))}
                    {keyFields.length === 0 && groups.length === 0 && <p className="p-6 text-center text-sm text-fg-muted">{t("editor.noMatch")}</p>}
                  </>
                )}
              </div>

              <div className="flex items-center justify-between gap-3 border-t border-ink/10 bg-well px-4 py-3">
                <span className="text-sm text-fg-muted">
                  {count === 0 ? t("editor.noChanges") : t("editor.pending", { count })}
                </span>
                <div className="flex gap-2">
                  <Button variant="ghost" disabled={count === 0} onClick={() => { setEdits({}); setBinEdits({}); }}>{t("editor.undo")}</Button>
                  <Button variant="glass" disabled={count === 0 || saving} onClick={() => void save(true)} title={t("editor.saveAsTitle")}>
                    <SaveAll size={16} /> {t("editor.saveAs")}
                  </Button>
                  <Button variant="primary" disabled={count === 0 || saving} onClick={() => void save(false)}>
                    <Save size={16} /> {saving ? t("editor.saving") : t("editor.save")}
                  </Button>
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
