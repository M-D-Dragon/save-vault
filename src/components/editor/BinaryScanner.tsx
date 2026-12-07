import { useEffect, useState } from "react";
import { Crosshair, Filter, FileSearch, Plus, Trash2 } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { cn, errMsg } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { useI18n, type TKey } from "@/lib/i18n";
import { NumberInput } from "./FieldRow";

export interface BinEdit { kind: api.NumKind; value: number }

const KINDS: { id: api.NumKind; label: TKey }[] = [
  { id: "i32", label: "scanner.kind.i32" },
  { id: "i64", label: "scanner.kind.i64" },
  { id: "f32", label: "scanner.kind.f32" },
  { id: "f64", label: "scanner.kind.f64" },
];
const SHOWN = 200;

interface Props {
  path: string;
  edits: Record<number, BinEdit>;
  onEdits: (e: Record<number, BinEdit>) => void;
}

function parseAddress(input: string): number | null {
  const clean = input.trim();
  if (!clean) return null;
  const num = clean.toLowerCase().startsWith("0x")
    ? parseInt(clean, 16)
    : clean.startsWith("#")
    ? parseInt(clean.slice(1), 16)
    : /^[0-9a-fA-F]+$/.test(clean) && /[a-fA-F]/.test(clean)
    ? parseInt(clean, 16)
    : parseInt(clean, 10);
  return Number.isFinite(num) && num >= 0 ? num : null;
}

export function BinaryScanner({ path, edits, onEdits }: Props) {
  const { t } = useI18n();
  const [kind, setKind] = useState<api.NumKind>("i32");
  const [text, setText] = useState("");
  const [result, setResult] = useState<api.ScanResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [bulk, setBulk] = useState("");
  const [manualAddr, setManualAddr] = useState("");
  const [manualVal, setManualVal] = useState("");
  const [stringHits, setStringHits] = useState<api.BinaryStringHit[]>([]);
  const [chunks, setChunks] = useState<api.BinaryChunkTag[]>([]);
  const [candidates, setCandidates] = useState<api.BinaryCandidateNum[]>([]);
  const [stringsOpen, setStringsOpen] = useState(true);
  const [candidatesOpen, setCandidatesOpen] = useState(true);

  useEffect(() => {
    setStringHits([]);
    setChunks([]);
    setCandidates([]);
    let active = true;
    api.autoInspectBinary(path).then((res) => {
      if (!active) return;
      setStringHits(res.strings);
      setChunks(res.chunks);
      setCandidates(res.candidates);
      setStringsOpen(res.strings.length > 0);
      setCandidatesOpen(res.candidates.length > 0 || res.chunks.length > 0);
    }).catch(() => {});
    return () => { active = false; };
  }, [path]);

  const run = async (refine: boolean) => {
    const value = Number(text);
    if (text.trim() === "" || !Number.isFinite(value)) return toast.info(t("scanner.needValue"));
    setBusy(true);
    try {
      const restrict = refine && result ? result.hits.map((h) => h.offset) : undefined;
      setResult(await api.scanBinary(path, kind, value, restrict));
    } catch (e) {
      toast.error(t("scanner.scanFailed"), { description: errMsg(e) });
    } finally {
      setBusy(false);
    }
  };

  const handleAddManual = () => {
    const offset = parseAddress(manualAddr);
    if (offset === null) {
      toast.error(t("scanner.addressPh"));
      return;
    }
    const val = Number(manualVal);
    if (manualVal.trim() === "" || !Number.isFinite(val)) {
      toast.info(t("scanner.needValue"));
      return;
    }
    onEdits({ ...edits, [offset]: { kind, value: val } });
    setManualAddr("");
    setManualVal("");
  };

  const handleRemoveEdit = (offset: number) => {
    const next = { ...edits };
    delete next[offset];
    onEdits(next);
  };

  const shown = result?.hits.slice(0, SHOWN) ?? [];
  const setAll = () => {
    const v = Number(bulk);
    if (bulk.trim() === "" || !Number.isFinite(v)) return;
    onEdits(Object.fromEntries(shown.map((h) => [h.offset, { kind, value: v }])));
  };

  const pendingEntries = Object.entries(edits);

  return (
    <div className="space-y-4">
      <div className="rounded-xl border border-ink/10 bg-well p-3 text-sm text-fg-muted">
        {t("scanner.help1")}<b className="text-fg">{t("scanner.refine")}</b>{t("scanner.help2")}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        {KINDS.map((k) => (
          <button
            key={k.id}
            onClick={() => { setKind(k.id); }}
            className={cn("rounded-lg border px-3 py-1.5 text-sm transition-colors", kind === k.id ? "border-accent bg-accent/20 text-fg" : "border-ink/10 text-fg-soft hover:bg-ink/[0.06]")}
          >
            {t(k.label)}
          </button>
        ))}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <input
          className="field-input w-56 tabular-nums"
          placeholder={t("scanner.valuePh")}
          inputMode="decimal"
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && void run(false)}
          aria-label={t("scanner.valuePh")}
        />
        <Button variant="primary" disabled={busy} onClick={() => void run(false)}><Crosshair size={15} /> {t("scanner.newScan")}</Button>
        <Button variant="glass" disabled={busy || !result || result.hits.length === 0} onClick={() => void run(true)}>
          <Filter size={15} /> {t("scanner.refine")}
        </Button>
      </div>

      <div className="flex flex-wrap items-center gap-2 rounded-xl border border-ink/10 bg-well/50 p-2.5">
        <span className="text-xs font-semibold uppercase tracking-wider text-fg-faint">
          {t("scanner.addByAddress")} :
        </span>
        <input
          className="field-input w-36 tabular-nums"
          placeholder={t("scanner.addressPh")}
          value={manualAddr}
          onChange={(e) => setManualAddr(e.target.value)}
          aria-label={t("scanner.addressPh")}
        />
        <input
          className="field-input w-36 tabular-nums"
          placeholder={t("scanner.newValue")}
          inputMode="decimal"
          value={manualVal}
          onChange={(e) => setManualVal(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && handleAddManual()}
          aria-label={t("scanner.newValue")}
        />
        <Button variant="glass" size="sm" onClick={handleAddManual}>
          <Plus size={14} /> {t("scanner.add")}
        </Button>
      </div>

      {stringHits.length > 0 && (
        <section className="rounded-xl border border-ink/10 bg-well/40 overflow-hidden">
          <button
            type="button"
            onClick={() => setStringsOpen((v) => !v)}
            className="flex w-full items-center justify-between gap-2 px-3 py-2 text-xs font-medium text-fg-soft hover:bg-ink/[0.04]"
          >
            <span className="flex items-center gap-2">
              <FileSearch size={14} className="text-accent-soft" />
              {t("scanner.stringsFound", { count: stringHits.length })}
            </span>
            <span className="text-[11px] text-fg-faint">{stringsOpen ? "▲" : "▼"}</span>
          </button>
          {stringsOpen && (
            <ul className="max-h-60 divide-y divide-ink/10 overflow-y-auto border-t border-ink/10 text-xs">
              {stringHits.slice(0, 100).map((s, idx) => (
                <li key={`${s.offset}-${idx}`} className="flex items-center justify-between gap-2 px-3 py-1.5">
                  <div className="min-w-0 flex-1 flex items-center gap-2">
                    <code className="shrink-0 text-[11px] text-fg-faint">
                      0x{s.offset.toString(16).toUpperCase().padStart(6, "0")}
                    </code>
                    <span className="rounded bg-ink/10 px-1 py-0.5 text-[10px] uppercase text-fg-muted">{s.encoding}</span>
                    <span className="truncate font-mono text-fg" title={s.text}>{s.text}</span>
                  </div>
                  {s.nearbyOffset !== null && s.nearbyI32 !== null && (
                    <button
                      type="button"
                      onClick={() => {
                        setKind("i32");
                        setManualAddr(`0x${s.nearbyOffset!.toString(16).toUpperCase()}`);
                        setManualVal(String(s.nearbyI32));
                      }}
                      className="shrink-0 rounded-md border border-accent/30 bg-accent/10 px-2 py-0.5 text-[11px] font-medium text-accent-soft hover:bg-accent/20"
                      title={t("scanner.useAddress")}
                    >
                      i32: {s.nearbyI32}
                    </button>
                  )}
                </li>
              ))}
            </ul>
          )}
        </section>
      )}

      {(chunks.length > 0 || candidates.length > 0) && (
        <section className="rounded-xl border border-ink/10 bg-well/40 overflow-hidden">
          <button
            type="button"
            onClick={() => setCandidatesOpen((v) => !v)}
            className="flex w-full items-center justify-between gap-2 px-3 py-2 text-xs font-medium text-fg-soft hover:bg-ink/[0.04]"
          >
            <span className="flex items-center gap-2">
              <Crosshair size={14} className="text-accent-soft" />
              {t("scanner.autoCandidates", { count: candidates.length + chunks.length })}
            </span>
            <span className="text-[11px] text-fg-faint">{candidatesOpen ? "▲" : "▼"}</span>
          </button>
          {candidatesOpen && (
            <div className="border-t border-ink/10 divide-y divide-ink/10 max-h-64 overflow-y-auto text-xs">
              {chunks.length > 0 && (
                <div className="flex flex-wrap gap-1.5 px-3 py-2 bg-ink/[0.02]">
                  <span className="text-[10px] font-semibold uppercase tracking-wider text-fg-faint mr-1 self-center">
                    {t("scanner.autoChunks")} :
                  </span>
                  {chunks.slice(0, 16).map((c) => (
                    <span key={`${c.offset}-${c.tag}`} className="rounded-md border border-ink/10 bg-surface px-1.5 py-0.5 font-mono text-[11px] text-fg-soft" title={c.detail}>
                      {c.tag} @ 0x{c.offset.toString(16).toUpperCase()}
                    </span>
                  ))}
                </div>
              )}
              {candidates.slice(0, 40).map((c) => {
                const current = edits[c.offset]?.value ?? c.value;
                return (
                  <div key={`${c.offset}-${c.kind}`} className="flex items-center justify-between gap-2 px-3 py-1.5">
                    <div className="min-w-0 flex items-center gap-2">
                      <code className="shrink-0 text-[11px] text-fg-faint">
                        0x{c.offset.toString(16).toUpperCase().padStart(6, "0")}
                      </code>
                      <span className="rounded bg-ink/10 px-1 py-0.5 text-[10px] uppercase text-fg-muted">{c.kind}</span>
                      <span className="truncate font-mono text-fg-soft">{c.context}</span>
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      <NumberInput
                        value={current}
                        onChange={(n) => onEdits({ ...edits, [c.offset]: { kind: c.kind, value: n } })}
                        className="w-28 h-7 text-xs"
                      />
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </section>
      )}

      {pendingEntries.length > 0 && (
        <section className="rounded-xl border border-accent/20 bg-accent/5 p-3 space-y-2">
          <div className="flex items-center justify-between">
            <h4 className="text-xs font-semibold uppercase tracking-wider text-accent-soft">
              {t("scanner.pendingEdits", { count: pendingEntries.length })}
            </h4>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => onEdits({})}
              className="text-xs text-fg-muted hover:text-rose-500"
            >
              {t("editor.undo")}
            </Button>
          </div>
          <ul className="divide-y divide-ink/10 rounded-lg border border-ink/10 bg-well">
            {pendingEntries.map(([offStr, e]) => {
              const offset = Number(offStr);
              return (
                <li
                  key={offset}
                  className="flex items-center justify-between gap-3 px-3 py-2 text-sm"
                >
                  <div className="flex items-center gap-3">
                    <code className="text-fg font-mono font-medium">
                      0x{offset.toString(16).toUpperCase().padStart(6, "0")}
                    </code>
                    <span className="rounded bg-ink/10 px-1.5 py-0.5 text-xs text-fg-muted font-mono uppercase">
                      {e.kind}
                    </span>
                  </div>
                  <div className="flex items-center gap-3">
                    <NumberInput
                      value={e.value}
                      onChange={(n) => onEdits({ ...edits, [offset]: { kind: e.kind, value: n } })}
                      className="w-32 border-accent-2/60"
                    />
                    <button
                      type="button"
                      onClick={() => handleRemoveEdit(offset)}
                      aria-label={t("scanner.removeEdit")}
                      title={t("scanner.removeEdit")}
                      className="rounded p-1 text-fg-faint hover:bg-rose-500/10 hover:text-rose-500 transition-colors"
                    >
                      <Trash2 size={14} />
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      )}

      {result && (
        <section>
          <div className="mb-2 flex items-center justify-between gap-3 px-1">
            <p className="text-sm text-fg-soft">
              {result.total === 0 ? t("scanner.noResult") : t("scanner.results", { count: result.total })}
              {result.truncated && <span className="text-amber-700 dark:text-amber-300">{t("scanner.truncated", { count: result.hits.length })}</span>}
            </p>
            {shown.length > 0 && (
              <div className="flex items-center gap-2">
                <input className="field-input w-36 tabular-nums" placeholder={t("scanner.newValue")} value={bulk} onChange={(e) => setBulk(e.target.value)} aria-label={t("scanner.applyAllAria")} />
                <Button variant="glass" size="sm" onClick={setAll}>{t("scanner.applyAll")}</Button>
              </div>
            )}
          </div>
          <ul className="divide-y divide-ink/5 rounded-xl border border-ink/10 bg-well">
            {shown.map((h) => {
              const e = edits[h.offset];
              return (
                <li key={h.offset} className="grid grid-cols-[120px_1fr_200px] items-center gap-3 px-3 py-1.5 text-sm">
                  <code className="text-fg-muted">0x{h.offset.toString(16).toUpperCase().padStart(6, "0")}</code>
                  <span className="tabular-nums text-fg-soft">{h.value}</span>
                  <NumberInput
                    value={e ? e.value : h.value}
                    onChange={(n) => onEdits({ ...edits, [h.offset]: { kind, value: n } })}
                    className={e && e.value !== h.value ? "border-accent-2/60" : ""}
                  />
                </li>
              );
            })}
          </ul>
          {result.hits.length > SHOWN && <p className="mt-2 px-1 text-xs text-fg-faint">{t("scanner.more", { count: result.hits.length - SHOWN })}</p>}
        </section>
      )}
    </div>
  );
}
