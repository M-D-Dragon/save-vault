import { useState } from "react";
import { Crosshair, Filter } from "lucide-react";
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

export function BinaryScanner({ path, edits, onEdits }: Props) {
  const { t } = useI18n();
  const [kind, setKind] = useState<api.NumKind>("i32");
  const [text, setText] = useState("");
  const [result, setResult] = useState<api.ScanResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [bulk, setBulk] = useState("");

  const run = async (refine: boolean) => {
    const value = Number(text);
    if (text.trim() === "" || !Number.isFinite(value)) return toast.info(t("scanner.needValue"));
    setBusy(true);
    try {
      const restrict = refine && result ? result.hits.map((h) => h.offset) : undefined;
      setResult(await api.scanBinary(path, kind, value, restrict));
      onEdits({});
    } catch (e) {
      toast.error(t("scanner.scanFailed"), { description: errMsg(e) });
    } finally {
      setBusy(false);
    }
  };

  const shown = result?.hits.slice(0, SHOWN) ?? [];
  const setAll = () => {
    const v = Number(bulk);
    if (bulk.trim() === "" || !Number.isFinite(v)) return;
    onEdits(Object.fromEntries(shown.map((h) => [h.offset, { kind, value: v }])));
  };

  return (
    <div className="space-y-4">
      <div className="rounded-xl border border-ink/10 bg-well p-3 text-sm text-fg-muted">
        {t("scanner.help1")}<b className="text-fg">{t("scanner.refine")}</b>{t("scanner.help2")}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        {KINDS.map((k) => (
          <button
            key={k.id}
            onClick={() => { setKind(k.id); setResult(null); onEdits({}); }}
            className={cn("rounded-lg border px-3 py-1.5 text-sm transition-colors", kind === k.id ? "border-accent bg-accent/20 text-fg" : "border-ink/10 text-fg-soft hover:bg-ink/[0.06]")}
          >
            {t(k.label)}
          </button>
        ))}
      </div>

      <div className="flex items-center gap-2">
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
