import { useEffect, useState } from "react";
import { ChevronLeft, ChevronRight, Binary } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { formatBytes, useI18n } from "@/lib/i18n";
import { errMsg } from "@/lib/utils";
import { Button } from "@/components/ui/button";

const PAGE_SIZE = 512; // 32 lignes de 16 octets

interface Props {
  path: string;
}

export function HexInspector({ path }: Props) {
  const { t } = useI18n();
  const [offset, setOffset] = useState(0);
  const [chunk, setChunk] = useState<api.HexChunk | null>(null);
  const [busy, setBusy] = useState(false);
  const [gotoText, setGotoText] = useState("");

  const loadChunk = async (off: number) => {
    setBusy(true);
    try {
      const res = await api.readBinaryChunk(path, off, PAGE_SIZE);
      setChunk(res);
      setOffset(res.offset);
    } catch (e) {
      toast.error("Impossible de lire les octets", { description: errMsg(e) });
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    void loadChunk(0);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path]);

  const handleGoto = (e: React.FormEvent) => {
    e.preventDefault();
    let target = 0;
    const clean = gotoText.trim().toLowerCase();
    if (clean.startsWith("0x")) {
      target = parseInt(clean.slice(2), 16);
    } else {
      target = parseInt(clean, 10);
    }
    if (Number.isFinite(target) && target >= 0) {
      const aligned = Math.floor(target / 16) * 16;
      void loadChunk(aligned);
    }
  };

  const totalSize = chunk?.totalSize ?? 0;
  const bytes = chunk?.bytes ?? [];

  // Découpe en lignes de 16 octets
  const rows: Array<{ off: number; hex1: string[]; hex2: string[]; ascii: string }> = [];
  for (let i = 0; i < bytes.length; i += 16) {
    const rowBytes = bytes.slice(i, i + 16);
    const hex1 = rowBytes.slice(0, 8).map((b) => b.toString(16).toUpperCase().padStart(2, "0"));
    const hex2 = rowBytes.slice(8, 16).map((b) => b.toString(16).toUpperCase().padStart(2, "0"));
    const ascii = rowBytes
      .map((b) => (b >= 32 && b <= 126 ? String.fromCharCode(b) : "."))
      .join("");
    rows.push({ off: offset + i, hex1, hex2, ascii });
  }

  const hasPrev = offset > 0;
  const hasNext = offset + PAGE_SIZE < totalSize;

  return (
    <div className="flex h-full flex-col overflow-hidden rounded-xl border border-ink/10 bg-well">
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-ink/10 bg-surface/50 px-4 py-2 text-xs">
        <div className="flex items-center gap-2">
          <Binary size={16} className="text-accent-soft" />
          <span className="font-semibold text-fg-soft">{t("editor.tabHex")}</span>
          <span className="text-fg-faint">·</span>
          <span className="text-fg-muted">
            {formatBytes(totalSize)} total
          </span>
          <span className="text-fg-faint">·</span>
          <span className="font-mono text-fg-muted">
            0x{offset.toString(16).toUpperCase().padStart(6, "0")} – 0x
            {Math.min(offset + PAGE_SIZE, totalSize).toString(16).toUpperCase().padStart(6, "0")}
          </span>
        </div>

        <div className="flex items-center gap-2">
          <form onSubmit={handleGoto} className="flex items-center gap-1.5">
            <input
              className="field-input h-7 w-28 font-mono text-xs"
              placeholder="0x0000"
              value={gotoText}
              onChange={(e) => setGotoText(e.target.value)}
            />
            <Button variant="ghost" size="sm" type="submit" disabled={busy}>
              Aller
            </Button>
          </form>

          <Button
            variant="ghost"
            size="sm"
            disabled={!hasPrev || busy}
            onClick={() => void loadChunk(Math.max(0, offset - PAGE_SIZE))}
            title={t("editor.hexPrev")}
          >
            <ChevronLeft size={14} />
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={!hasNext || busy}
            onClick={() => void loadChunk(offset + PAGE_SIZE)}
            title={t("editor.hexNext")}
          >
            <ChevronRight size={14} />
          </Button>
        </div>
      </div>

      <div className="flex-1 overflow-auto p-4 font-mono text-xs leading-relaxed select-text">
        <div className="min-w-[620px]">
          <div className="mb-2 grid grid-cols-[80px_1fr_160px] gap-4 text-fg-faint border-b border-ink/5 pb-1">
            <span>{t("editor.hexOffset")}</span>
            <span>{t("editor.hexBytes")}</span>
            <span>{t("editor.hexAscii")}</span>
          </div>

          <div className="space-y-1">
            {rows.map((r) => (
              <div key={r.off} className="grid grid-cols-[80px_1fr_160px] gap-4 hover:bg-ink/[0.04] rounded px-1">
                <span className="text-fg-muted">
                  0x{r.off.toString(16).toUpperCase().padStart(6, "0")}
                </span>
                <span className="tracking-wide">
                  <span className="text-fg-soft">{r.hex1.join(" ")}</span>
                  <span className="text-fg-faint mx-2">|</span>
                  <span className="text-fg-soft">{r.hex2.join(" ")}</span>
                </span>
                <span className="text-accent-soft font-mono tracking-widest">{r.ascii}</span>
              </div>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
