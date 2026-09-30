import { useState } from "react";
import { Dialog } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { useI18n } from "@/lib/i18n";
import type { FieldKind } from "@/lib/api";

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  format: string;
  existingSections: string[];
  onAdd: (path: string[], kind: FieldKind, value: unknown) => void;
}

export function AddFieldDialog({
  open,
  onOpenChange,
  format,
  existingSections,
  onAdd,
}: Props) {
  const { t } = useI18n();
  const [section, setSection] = useState("");
  const [key, setKey] = useState("");
  const [kind, setKind] = useState<FieldKind>("number");
  const [rawValue, setRawValue] = useState("0");

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmedKey = key.trim();
    if (!trimmedKey) return;

    let value: unknown;
    if (kind === "number") {
      const n = Number(rawValue);
      value = Number.isFinite(n) ? n : 0;
    } else if (kind === "boolean") {
      value = rawValue === "true";
    } else {
      value = rawValue;
    }

    const path: string[] = [];
    if (section.trim()) {
      path.push(...section.trim().split("/").filter(Boolean));
    }
    path.push(trimmedKey);

    onAdd(path, kind, value);
    setKey("");
    setRawValue(kind === "number" ? "0" : kind === "boolean" ? "true" : "");
    onOpenChange(false);
  };

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("editor.addFieldTitle")}
    >
      <form onSubmit={handleSubmit} className="space-y-4">
        <div>
          <label className="mb-1 block text-xs font-medium text-fg-muted">
            {t("editor.fieldSection")}
          </label>
          {existingSections.length > 0 && format === "ini" ? (
            <div className="flex gap-2">
              <input
                className="field-input flex-1"
                placeholder="General"
                value={section}
                onChange={(e) => setSection(e.target.value)}
                list="existing-sections"
              />
              <datalist id="existing-sections">
                {existingSections.map((s) => (
                  <option key={s} value={s} />
                ))}
              </datalist>
            </div>
          ) : (
            <input
              className="field-input w-full"
              placeholder={format === "json" ? "stats / player (optionnel)" : "General"}
              value={section}
              onChange={(e) => setSection(e.target.value)}
            />
          )}
        </div>

        <div>
          <label className="mb-1 block text-xs font-medium text-fg-muted">
            {t("editor.fieldName")} *
          </label>
          <input
            className="field-input w-full"
            placeholder="gold / level / difficulty"
            value={key}
            onChange={(e) => setKey(e.target.value)}
            required
            autoFocus
          />
        </div>

        <div className="grid grid-cols-2 gap-3">
          <div>
            <label className="mb-1 block text-xs font-medium text-fg-muted">
              {t("editor.fieldType")}
            </label>
            <select
              className="field-input w-full"
              value={kind}
              onChange={(e) => {
                const newKind = e.target.value as FieldKind;
                setKind(newKind);
                if (newKind === "number") setRawValue("0");
                else if (newKind === "boolean") setRawValue("true");
                else setRawValue("");
              }}
            >
              <option value="number">{t("editor.filterNumbers")}</option>
              <option value="string">{t("editor.filterStrings")}</option>
              <option value="boolean">{t("editor.filterBooleans")}</option>
            </select>
          </div>

          <div>
            <label className="mb-1 block text-xs font-medium text-fg-muted">
              {t("editor.fieldValue")}
            </label>
            {kind === "boolean" ? (
              <select
                className="field-input w-full"
                value={rawValue}
                onChange={(e) => setRawValue(e.target.value)}
              >
                <option value="true">true</option>
                <option value="false">false</option>
              </select>
            ) : (
              <input
                className="field-input w-full"
                type={kind === "number" ? "number" : "text"}
                value={rawValue}
                onChange={(e) => setRawValue(e.target.value)}
              />
            )}
          </div>
        </div>

        <div className="flex justify-end gap-2 pt-2">
          <Button variant="ghost" type="button" onClick={() => onOpenChange(false)}>
            {t("common.cancel")}
          </Button>
          <Button variant="primary" type="submit" disabled={!key.trim()}>
            {t("editor.fieldAddConfirm")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
