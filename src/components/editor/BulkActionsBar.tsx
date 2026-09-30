import { useState } from "react";
import { Layers, Check } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useI18n } from "@/lib/i18n";
import type { Field } from "@/lib/api";

interface Props {
  filteredFields: Field[];
  onApplyBulk: (modifier: (field: Field) => unknown) => void;
}

export function BulkActionsBar({ filteredFields, onApplyBulk }: Props) {
  const { t } = useI18n();
  const [val, setVal] = useState("");

  if (filteredFields.length === 0) return null;

  const hasNumbers = filteredFields.some((f) => f.kind === "number");
  const hasBooleans = filteredFields.some((f) => f.kind === "boolean");

  const handleApplyCustom = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = val.trim();
    if (!trimmed) return;

    onApplyBulk((f) => {
      if (f.kind === "number") {
        const n = Number(trimmed);
        return Number.isFinite(n) ? n : f.value;
      }
      if (f.kind === "boolean") {
        return trimmed.toLowerCase() === "true" || trimmed === "1";
      }
      return trimmed;
    });
    setVal("");
  };

  return (
    <div className="mb-3 flex flex-wrap items-center justify-between gap-2.5 rounded-xl border border-accent/20 bg-accent/[0.07] px-3 py-2 text-xs">
      <div className="flex items-center gap-2 text-fg">
        <Layers className="h-4 w-4 text-accent-soft shrink-0" />
        <span className="font-semibold text-accent-soft">
          {t("editor.bulkFiltered", { count: filteredFields.length })}
        </span>
      </div>

      <div className="flex flex-wrap items-center gap-1.5">
        {hasNumbers && (
          <div className="flex items-center gap-1 mr-1">
            <button
              type="button"
              onClick={() => onApplyBulk((f) => (f.kind === "number" ? Number(f.value || 0) + 1000 : f.value))}
              className="rounded border border-ink/10 bg-surface/50 px-2 py-1 text-[11px] font-medium text-fg-soft hover:bg-accent/20 hover:text-accent-soft transition-colors"
              title="+1 000"
            >
              +1k
            </button>
            <button
              type="button"
              onClick={() => onApplyBulk((f) => (f.kind === "number" ? Number(f.value || 0) + 10000 : f.value))}
              className="rounded border border-ink/10 bg-surface/50 px-2 py-1 text-[11px] font-medium text-fg-soft hover:bg-accent/20 hover:text-accent-soft transition-colors"
              title="+10 000"
            >
              +10k
            </button>
            <button
              type="button"
              onClick={() => onApplyBulk((f) => (f.kind === "number" ? Number(f.value || 0) * 2 : f.value))}
              className="rounded border border-ink/10 bg-surface/50 px-2 py-1 text-[11px] font-medium text-fg-soft hover:bg-accent/20 hover:text-accent-soft transition-colors"
              title="x2"
            >
              x2
            </button>
            <button
              type="button"
              onClick={() => onApplyBulk((f) => (f.kind === "number" ? 999999 : f.value))}
              className="rounded border border-ink/10 bg-surface/50 px-2 py-1 text-[11px] font-medium text-fg-soft hover:bg-accent/20 hover:text-accent-soft transition-colors"
              title="999 999"
            >
              Max
            </button>
          </div>
        )}

        {hasBooleans && (
          <div className="flex items-center gap-1 mr-1">
            <button
              type="button"
              onClick={() => onApplyBulk((f) => (f.kind === "boolean" ? true : f.value))}
              className="rounded border border-ink/10 bg-surface/50 px-2 py-1 text-[11px] font-medium text-fg-soft hover:bg-accent/20 hover:text-accent-soft transition-colors"
            >
              {t("editor.bulkAllTrue")}
            </button>
            <button
              type="button"
              onClick={() => onApplyBulk((f) => (f.kind === "boolean" ? false : f.value))}
              className="rounded border border-ink/10 bg-surface/50 px-2 py-1 text-[11px] font-medium text-fg-soft hover:bg-accent/20 hover:text-accent-soft transition-colors"
            >
              {t("editor.bulkAllFalse")}
            </button>
          </div>
        )}

        <form onSubmit={handleApplyCustom} className="flex items-center gap-1.5">
          <input
            type="text"
            value={val}
            onChange={(e) => setVal(e.target.value)}
            placeholder={t("editor.bulkValuePh")}
            className="w-28 rounded-lg bg-well/80 border border-ink/10 px-2 py-1 text-xs text-fg focus:outline-none focus:border-accent"
          />
          <Button type="submit" variant="glass" size="sm" disabled={!val.trim()} className="gap-1 py-1 h-auto text-xs">
            <Check className="h-3 w-3" />
            {t("editor.bulkApply")}
          </Button>
        </form>
      </div>
    </div>
  );
}
