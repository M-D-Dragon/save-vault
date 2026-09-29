import { useCallback, useEffect, useMemo, useState } from "react";
import { AlertTriangle, FileJson, RotateCcw, Save, Search, Sparkles } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { useApp } from "@/lib/store";
import { cn, errMsg, formatBytes } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Cover } from "@/components/GameCard";

const keyOf = (path: string[]) => JSON.stringify(path);
const KEY_RE = /gold|money|cash|coin|credit|argent|gem|health|\bhp\b|mana|level|niveau|\bxp\b|exp|score|souls|currency|points?/i;

function NumberInput({ value, onChange }: { value: number; onChange: (n: number) => void }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  return (
    <input
      className="field-input text-right tabular-nums"
      inputMode="decimal"
      value={text}
      onChange={(e) => {
        setText(e.target.value);
        const n = Number(e.target.value);
        if (e.target.value.trim() !== "" && Number.isFinite(n)) onChange(n);
      }}
      onBlur={() => setText(String(value))}
    />
  );
}

function FieldRow({
  field, label, current, changed, onChange, onReset,
}: {
  field: api.Field; label: string; current: unknown; changed: boolean;
  onChange: (v: unknown) => void; onReset: () => void;
}) {
  return (
    <div className="grid grid-cols-[1fr_minmax(160px,260px)_28px] items-center gap-3 rounded-lg px-2 py-1.5 hover:bg-white/[0.03]">
      <label className="flex min-w-0 items-center gap-2 text-sm text-zinc-300">
        {changed && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-neon-cyan" aria-label="modifié" />}
        <span className="truncate" title={field.path.join(" › ")}>{label}</span>
      </label>
      {field.kind === "boolean" ? (
        <Switch checked={current === true} onCheckedChange={onChange} aria-label={label} />
      ) : field.kind === "number" ? (
        <NumberInput value={current as number} onChange={onChange} />
      ) : (
        <input className="field-input" value={String(current ?? "")} onChange={(e) => onChange(e.target.value)} />
      )}
      <button
        onClick={onReset}
        className={cn("text-zinc-500 hover:text-white", !changed && "invisible")}
        title="Rétablir la valeur d'origine"
        aria-label="Rétablir la valeur d'origine"
      >
        <RotateCcw size={14} />
      </button>
    </div>
  );
}

export default function Editor() {
  const { games, editorGameId, openEditor, settings, backupGame } = useApp();
  const game = games.find((g) => g.id === editorGameId) ?? null;

  const [files, setFiles] = useState<api.EditableFile[]>([]);
  const [file, setFile] = useState<api.EditableFile | null>(null);
  const [doc, setDoc] = useState<api.SaveDocument | null>(null);
  const [edits, setEdits] = useState<Record<string, unknown>>({});
  const [query, setQuery] = useState("");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setFile(null); setDoc(null); setEdits({}); setFiles([]);
    if (!game) return;
    api.listEditableFiles(game.savePath).then(setFiles).catch((e) => toast.error("Lecture impossible", { description: errMsg(e) }));
  }, [game]);

  const load = useCallback(async (f: api.EditableFile) => {
    setFile(f); setEdits({}); setQuery("");
    try {
      setDoc(await api.readSaveFile(f.path));
    } catch (e) {
      setDoc(null);
      toast.error("Fichier illisible", { description: errMsg(e) });
    }
  }, []);

  const labelOf = (f: api.Field) => (f.path.length > 1 ? f.path.slice(1).join(" › ") : f.path[0] || "(valeur racine)");
  const groupOf = (f: api.Field) => (f.path.length > 1 ? f.path[0] : doc?.format === "ini" ? f.path[0] || "Général" : "Général");

  const { keyFields, groups } = useMemo(() => {
    const q = query.trim().toLowerCase();
    const shown = (doc?.fields ?? []).filter((f) => !q || f.path.join(" ").toLowerCase().includes(q));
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
  }, [doc, query]);

  const changes: api.FieldChange[] = (doc?.fields ?? [])
    .filter((f) => keyOf(f.path) in edits && edits[keyOf(f.path)] !== f.value)
    .map((f) => ({ path: f.path, value: edits[keyOf(f.path)] }));

  const save = async () => {
    if (!game || !file || changes.length === 0) return;
    setSaving(true);
    try {
      if (settings.backupBeforeEdit && !(await backupGame(game, "avant-edition"))) return;
      await api.writeSaveFile(file.path, changes);
      toast.success("Sauvegarde modifiée", { description: `${changes.length} valeur${changes.length > 1 ? "s" : ""} enregistrée${changes.length > 1 ? "s" : ""} dans ${file.relative}` });
      await load(file);
    } catch (e) {
      toast.error("Enregistrement impossible", { description: errMsg(e) });
    } finally {
      setSaving(false);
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

  // --- Étape 1 : choisir un jeu ---
  if (!game) {
    const editable = games.filter((g) => g.editableCount > 0);
    return (
      <div className="h-full overflow-y-auto pr-2">
        <h1 className="font-display text-2xl font-semibold">Éditeur</h1>
        <p className="mb-6 text-sm text-zinc-400">Choisissez un jeu contenant des fichiers .json ou .ini.</p>
        {editable.length === 0 ? (
          <div className="glass max-w-md rounded-2xl p-8">
            <p className="font-display font-semibold">Rien à modifier pour le moment</p>
            <p className="mt-2 text-sm text-zinc-400">Aucun jeu détecté ne contient de fichier .json ou .ini lisible.</p>
          </div>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(240px,1fr))] gap-3">
            {editable.map((g) => (
              <button key={g.id} onClick={() => openEditor(g.id)} className="glass flex items-center gap-3 rounded-2xl p-3 text-left transition-colors hover:border-neon/50">
                <Cover name={g.name} className="h-12 w-12 shrink-0 rounded-xl [&_span]:text-lg" />
                <div className="min-w-0">
                  <p className="truncate text-sm font-semibold">{g.name}</p>
                  <p className="text-xs text-zinc-400">{g.editableCount} fichier{g.editableCount > 1 ? "s" : ""} éditable{g.editableCount > 1 ? "s" : ""}</p>
                </div>
              </button>
            ))}
          </div>
        )}
      </div>
    );
  }

  // --- Étape 2 : fichier + formulaire ---
  return (
    <div className="flex h-full flex-col">
      <header className="mb-4 flex items-center gap-3">
        <Cover name={game.name} className="h-11 w-11 rounded-xl [&_span]:text-base" />
        <div className="mr-auto">
          <h1 className="font-display text-xl font-semibold">{game.name}</h1>
          <button className="text-xs text-neon-soft hover:underline" onClick={() => openEditor(null)}>Changer de jeu</button>
        </div>
        <div className="relative">
          <Search size={15} className="absolute left-3 top-1/2 -translate-y-1/2 text-zinc-500" />
          <input className="field-input w-64 pl-9" placeholder="Filtrer les champs" value={query} onChange={(e) => setQuery(e.target.value)} aria-label="Filtrer les champs" />
        </div>
      </header>

      <div className="flex min-h-0 flex-1 gap-4">
        <div className="glass w-64 shrink-0 space-y-1 overflow-y-auto rounded-2xl p-2">
          {files.map((f) => (
            <button key={f.path} onClick={() => void load(f)} className={cn("flex w-full items-center gap-2 rounded-xl px-3 py-2 text-left text-sm transition-colors", file?.path === f.path ? "bg-neon/15 text-white" : "text-zinc-300 hover:bg-white/[0.06]")}>
              <FileJson size={15} className="shrink-0 text-neon-soft" />
              <span className="min-w-0 flex-1 truncate" title={f.relative}>{f.relative}</span>
              <span className="text-[11px] text-zinc-500">{formatBytes(f.sizeBytes)}</span>
            </button>
          ))}
          {files.length === 0 && <p className="p-3 text-sm text-zinc-400">Aucun fichier éditable.</p>}
        </div>

        <div className="glass flex min-w-0 flex-1 flex-col overflow-hidden rounded-2xl">
          {!doc ? (
            <p className="m-auto text-sm text-zinc-400">Sélectionnez un fichier à gauche.</p>
          ) : (
            <>
              <div className="flex items-start gap-2 border-b border-white/10 bg-amber-400/5 px-4 py-2.5 text-xs text-amber-200/90">
                <AlertTriangle size={14} className="mt-0.5 shrink-0" />
                <span>
                  Fermez le jeu avant d'enregistrer.
                  {doc.format === "ini" && " Les commentaires d'un fichier INI ne sont pas conservés."}
                  {doc.truncated && " Fichier volumineux : seuls les 3000 premiers champs sont affichés."}
                </span>
              </div>
              <div className="flex-1 overflow-y-auto p-3">
                {keyFields.length > 0 && (
                  <section className="mb-4 rounded-xl border border-neon/30 bg-neon/[0.06] p-2">
                    <h3 className="mb-1 flex items-center gap-2 px-2 pt-1 font-display text-sm font-semibold"><Sparkles size={14} className="text-neon-soft" /> Valeurs clés</h3>
                    {keyFields.map((f) => row(f, f.path.join(" › ")))}
                  </section>
                )}
                {groups.map(([name, fields]) => (
                  <details key={name} open={doc.fields.length <= 200} className="mb-2 rounded-xl border border-white/10 bg-black/15">
                    <summary className="cursor-pointer select-none px-4 py-2.5 font-display text-sm font-semibold">
                      {name} <span className="ml-1 text-xs font-normal text-zinc-500">{fields.length}</span>
                    </summary>
                    <div className="px-2 pb-2">{fields.map((f) => row(f, labelOf(f)))}</div>
                  </details>
                ))}
                {keyFields.length === 0 && groups.length === 0 && <p className="p-6 text-center text-sm text-zinc-400">Aucun champ ne correspond au filtre.</p>}
              </div>
              <div className="flex items-center justify-between gap-3 border-t border-white/10 bg-black/20 px-4 py-3">
                <span className="text-sm text-zinc-400">
                  {changes.length === 0 ? "Aucune modification" : `${changes.length} modification${changes.length > 1 ? "s" : ""} en attente`}
                </span>
                <div className="flex gap-2">
                  <Button variant="ghost" disabled={changes.length === 0} onClick={() => setEdits({})}>Annuler</Button>
                  <Button variant="neon" disabled={changes.length === 0 || saving} onClick={save}>
                    <Save size={16} /> {saving ? "Enregistrement…" : "Enregistrer"}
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
