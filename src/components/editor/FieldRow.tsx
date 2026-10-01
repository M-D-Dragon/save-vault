import { memo, useEffect, useState } from "react";
import { RotateCcw } from "lucide-react";
import type { Field } from "@/lib/api";
import { cn } from "@/lib/utils";
import { Switch } from "@/components/ui/switch";
import { useI18n } from "@/lib/i18n";

export function NumberInput({
  value, onChange, className,
}: { value: number; onChange: (n: number) => void; className?: string }) {
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  return (
    <input
      className={cn("field-input text-right tabular-nums", className)}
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

export function QuickBoost({
  value,
  onChange,
}: {
  value: number;
  onChange: (n: number) => void;
}) {
  return (
    <div className="flex items-center gap-1 opacity-70 hover:opacity-100 transition-opacity">
      <button
        type="button"
        onClick={() => onChange(value + 1000)}
        className="rounded border border-ink/10 px-1.5 py-0.5 text-[10px] font-medium text-fg-muted hover:bg-accent/15 hover:text-accent-soft transition-colors"
        title="+1 000"
      >
        +1k
      </button>
      <button
        type="button"
        onClick={() => onChange(value + 10000)}
        className="rounded border border-ink/10 px-1.5 py-0.5 text-[10px] font-medium text-fg-muted hover:bg-accent/15 hover:text-accent-soft transition-colors"
        title="+10 000"
      >
        +10k
      </button>
      <button
        type="button"
        onClick={() => onChange(value * 2)}
        className="rounded border border-ink/10 px-1.5 py-0.5 text-[10px] font-medium text-fg-muted hover:bg-accent/15 hover:text-accent-soft transition-colors"
        title="x2"
      >
        x2
      </button>
      <button
        type="button"
        onClick={() => onChange(999999)}
        className="rounded border border-ink/10 px-1.5 py-0.5 text-[10px] font-medium text-fg-muted hover:bg-accent/15 hover:text-accent-soft transition-colors"
        title="999 999"
      >
        Max
      </button>
    </div>
  );
}

export const FieldRow = memo(function FieldRow({
  field, label, current, changed, isKey = false, onChange, onReset,
}: {
  field: Field; label: string; current: unknown; changed: boolean; isKey?: boolean;
  onChange: (v: unknown) => void; onReset: () => void;
}) {
  const { t } = useI18n();
  return (
    <div className="grid grid-cols-[1fr_minmax(180px,340px)_28px] items-center gap-3 rounded-lg px-2 py-1.5 hover:bg-ink/[0.03]">
      <label className="flex min-w-0 items-center gap-2 text-sm text-fg-soft">
        {changed && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent-2" aria-label={t("field.modified")} />}
        <span className="truncate" title={field.path.join(" › ")}>{label}</span>
      </label>
      <div className="flex items-center justify-end gap-2">
        {field.kind === "boolean" ? (
          <Switch checked={current === true} onCheckedChange={onChange} aria-label={label} />
        ) : field.kind === "number" ? (
          <>
            {isKey && <QuickBoost value={Number(current) || 0} onChange={onChange as (n: number) => void} />}
            <NumberInput value={current as number} onChange={onChange as (n: number) => void} className="w-36" />
          </>
        ) : (
          <input className="field-input w-full" value={String(current ?? "")} onChange={(e) => onChange(e.target.value)} />
        )}
      </div>
      <button
        onClick={onReset}
        className={cn("text-fg-faint hover:text-fg", !changed && "invisible")}
        title={t("field.reset")}
        aria-label={t("field.reset")}
      >
        <RotateCcw size={14} />
      </button>
    </div>
  );
});
