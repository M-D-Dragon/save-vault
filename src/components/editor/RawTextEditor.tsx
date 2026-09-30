import { useMemo, useState } from "react";
import { Check, CheckCircle2, Code2, Copy, Sparkles, XCircle } from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { useI18n } from "@/lib/i18n";

interface Props {
  initialText: string;
  format: string;
  value: string;
  onChange: (val: string) => void;
}

export function RawTextEditor({ initialText, format, value, onChange }: Props) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);

  const jsonStatus = useMemo(() => {
    if (format !== "json") return null;
    const trimmed = value.trim();
    if (!trimmed) return { valid: true };
    try {
      JSON.parse(trimmed);
      return { valid: true };
    } catch (e) {
      return { valid: false, error: (e as Error).message };
    }
  }, [value, format]);

  const handleFormat = () => {
    if (format !== "json") return;
    try {
      const parsed = JSON.parse(value);
      const pretty = JSON.stringify(parsed, null, 2);
      onChange(pretty);
      toast.success(t("editor.formatJsonDone"));
    } catch (e) {
      toast.error(t("editor.jsonInvalid", { error: (e as Error).message }));
    }
  };

  const handleCopy = () => {
    void navigator.clipboard.writeText(value);
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };

  const lines = value.split("\n");
  const lineCount = lines.length;

  return (
    <div className="flex h-full flex-col overflow-hidden rounded-xl border border-ink/10 bg-well">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-ink/10 bg-surface/50 px-4 py-2">
        <div className="flex items-center gap-2">
          <Code2 size={16} className="text-accent-soft" />
          <span className="text-xs font-semibold uppercase tracking-wider text-fg-muted">
            {format}
          </span>
          <span className="text-xs text-fg-faint">·</span>
          <span className="text-xs text-fg-muted">
            {lineCount} {lineCount > 1 ? "lignes" : "ligne"} · {value.length} car.
          </span>
          {jsonStatus && (
            <div
              className={`flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium ${
                jsonStatus.valid
                  ? "bg-emerald-500/10 text-emerald-600 dark:text-emerald-400"
                  : "bg-rose-500/10 text-rose-600 dark:text-rose-400"
              }`}
            >
              {jsonStatus.valid ? (
                <>
                  <CheckCircle2 size={12} />
                  <span>{t("editor.jsonValid")}</span>
                </>
              ) : (
                <>
                  <XCircle size={12} />
                  <span className="max-w-[240px] truncate" title={jsonStatus.error}>
                    {t("editor.jsonInvalid", { error: jsonStatus.error ?? "" })}
                  </span>
                </>
              )}
            </div>
          )}
        </div>

        <div className="flex items-center gap-2">
          {format === "json" && (
            <Button variant="ghost" size="sm" onClick={handleFormat} title={t("editor.formatJson")}>
              <Sparkles size={14} className="text-accent-soft" />
              {t("editor.formatJson")}
            </Button>
          )}
          <Button variant="ghost" size="sm" onClick={handleCopy} title="Copier tout le contenu">
            {copied ? <Check size={14} className="text-emerald-500" /> : <Copy size={14} />}
            {copied ? "Copié" : "Copier"}
          </Button>
          {value !== initialText && (
            <Button variant="ghost" size="sm" onClick={() => onChange(initialText)}>
              {t("editor.undo")}
            </Button>
          )}
        </div>
      </div>

      <div className="relative flex min-h-0 flex-1 overflow-hidden font-mono text-xs">
        <textarea
          value={value}
          onChange={(e) => onChange(e.target.value)}
          spellCheck={false}
          className="h-full w-full resize-none bg-transparent p-4 font-mono leading-relaxed text-fg focus:outline-none"
          placeholder={t("editor.rawHelp")}
        />
      </div>
    </div>
  );
}
