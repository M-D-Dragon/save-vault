import { useEffect, useState, type ReactNode } from "react";
import type { Field } from "@/lib/api";
import { useI18n } from "@/lib/i18n";

const PAGE = 200;

/** Groupe repliable : les lignes ne sont créées qu'à l'ouverture, par paquets (un monde Unreal peut avoir des dizaines de milliers de champs). */
export function FieldGroup({
  name, fields, defaultOpen, renderRow,
}: {
  name: string;
  fields: Field[];
  defaultOpen: boolean;
  renderRow: (f: Field) => ReactNode;
}) {
  const { t } = useI18n();
  const [open, setOpen] = useState(defaultOpen);
  const [limit, setLimit] = useState(PAGE);
  useEffect(() => setOpen(defaultOpen), [defaultOpen]);
  useEffect(() => setLimit(PAGE), [fields.length]);

  return (
    <details open={open} onToggle={(e) => setOpen(e.currentTarget.open)} className="mb-2 rounded-xl border border-ink/10 bg-well">
      <summary className="cursor-pointer select-none px-4 py-2.5 font-display text-sm font-semibold">
        {name} <span className="ml-1 text-xs font-normal text-fg-faint">{fields.length}</span>
      </summary>
      {open && (
        <div className="px-2 pb-2">
          {fields.slice(0, limit).map(renderRow)}
          {fields.length > limit && (
            <button
              type="button"
              onClick={() => setLimit((l) => l + PAGE * 2)}
              className="mt-1 w-full rounded-lg border border-ink/10 py-1.5 text-xs text-fg-muted transition-colors hover:bg-ink/[0.04] hover:text-fg"
            >
              {t("editor.showMore", { count: Math.min(PAGE * 2, fields.length - limit) })}
            </button>
          )}
        </div>
      )}
    </details>
  );
}
