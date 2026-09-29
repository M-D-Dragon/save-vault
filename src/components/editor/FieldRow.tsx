import { useEffect, useState } from "react";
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

export function FieldRow({
  field, label, current, changed, onChange, onReset,
}: {
  field: Field; label: string; current: unknown; changed: boolean;
  onChange: (v: unknown) => void; onReset: () => void;
}) {
  const { t } = useI18n();
  return (
    <div className="grid grid-cols-[1fr_minmax(160px,260px)_28px] items-center gap-3 rounded-lg px-2 py-1.5 hover:bg-ink/[0.03]">
      <label className="flex min-w-0 items-center gap-2 text-sm text-fg-soft">
        {changed && <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-accent-2" aria-label={t("field.modified")} />}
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
        className={cn("text-fg-faint hover:text-fg", !changed && "invisible")}
        title={t("field.reset")}
        aria-label={t("field.reset")}
      >
        <RotateCcw size={14} />
      </button>
    </div>
  );
}
