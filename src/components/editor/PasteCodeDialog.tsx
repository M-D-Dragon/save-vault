import { useState } from "react";
import { Code, Sparkles } from "lucide-react";
import { toast } from "sonner";
import { Dialog } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { useI18n } from "@/lib/i18n";
import { errMsg } from "@/lib/utils";
import * as api from "@/lib/api";

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onCodeLoaded: (doc: api.SaveDocument, rawCode: string) => void;
}

export function PasteCodeDialog({ open, onOpenChange, onCodeLoaded }: Props) {
  const { t } = useI18n();
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const clean = code.trim();
    if (!clean) return;

    setBusy(true);
    try {
      const doc = await api.decodeSaveCode(clean);
      onCodeLoaded(doc, clean);
      setCode("");
      onOpenChange(false);
      toast.success(t("editor.pasteCodeSuccess"));
    } catch (err) {
      toast.error(t("editor.pasteCodeError"), { description: errMsg(err) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(v) => {
        if (!busy) onOpenChange(v);
      }}
      title={t("editor.pasteCodeTitle")}
    >
      <form onSubmit={handleSubmit} className="space-y-4">
        <p className="text-xs text-fg-muted leading-relaxed">
          {t("editor.pasteCodeDesc")}
        </p>

        <div>
          <label className="block text-xs font-medium text-fg-muted mb-1.5">
            {t("editor.pasteCodeLabel")}
          </label>
          <textarea
            value={code}
            onChange={(e) => setCode(e.target.value)}
            rows={8}
            placeholder={t("editor.pasteCodePlaceholder")}
            disabled={busy}
            className="w-full rounded-xl bg-well/70 border border-ink/10 px-3 py-2.5 font-mono text-xs text-fg focus:outline-none focus:border-accent resize-none placeholder:text-fg-faint"
            autoFocus
          />
        </div>

        <div className="flex items-center justify-between pt-2">
          <div className="flex items-center gap-1.5 text-[11px] text-fg-faint">
            <Sparkles className="w-3.5 h-3.5 text-accent-soft" />
            <span>{t("editor.pasteCodeHint")}</span>
          </div>

          <div className="flex items-center gap-2">
            <Button
              type="button"
              variant="ghost"
              disabled={busy}
              onClick={() => onOpenChange(false)}
            >
              {t("common.cancel")}
            </Button>
            <Button
              type="submit"
              variant="primary"
              disabled={busy || !code.trim()}
              className="gap-1.5"
            >
              <Code className="w-3.5 h-3.5" />
              {busy ? t("editor.analyzing") : t("editor.analyzeCode")}
            </Button>
          </div>
        </div>
      </form>
    </Dialog>
  );
}
