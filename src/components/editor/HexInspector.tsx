import { useEffect, useMemo, useState } from "react";
import { ChevronLeft, ChevronRight, Binary, GitCompare, ShieldCheck } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { formatBytes, formatDateTime, useI18n } from "@/lib/i18n";
import { cn, errMsg } from "@/lib/utils";
import { Button } from "@/components/ui/button";

const PAGE_SIZE = 512; // 32 lignes de 16 octets

interface Props {
  path: string;
  game?: api.DetectedGame | null;
  backups?: api.BackupInfo[];
}

export function HexInspector({ path, game, backups = [] }: Props) {
  const { t } = useI18n();
  const [offset, setOffset] = useState(0);
  const [chunk, setChunk] = useState<api.HexChunk | null>(null);
  const [busy, setBusy] = useState(false);
  const [gotoText, setGotoText] = useState("");
  const [diffBackupId, setDiffBackupId] = useState("");
  const [diffResult, setDiffResult] = useState<api.BinaryDiffResult | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);
  const [checksums, setChecksums] = useState<api.ChecksumReport | null>(null);
  const [repairBusy, setRepairBusy] = useState(false);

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
    setDiffBackupId("");
    setDiffResult(null);
    void loadChunk(0);
    api.fileChecksums(path).then(setChecksums).catch(() => setChecksums(null));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path]);

  const handleRepairBnd4 = async () => {
    setRepairBusy(true);
    try {
      const updated = await api.repairFromsoftChecksums(path);
      toast.success(t("editor.bnd4Repaired", { count: updated }));
      const next = await api.fileChecksums(path);
      setChecksums(next);
    } catch (e) {
      toast.error(t("common.error"), { description: errMsg(e) });
    } finally {
      setRepairBusy(false);
    }
  };

  const runBinaryDiff = async (id: string) => {
    setDiffBackupId(id);
    if (!id || !game) {
      setDiffResult(null);
      return;
    }
    setDiffLoading(true);
    try {
      const res = await api.diffBinaryWithBackup(game, id, path);
      setDiffResult(res);
    } catch (e) {
      setDiffResult(null);
      toast.error(t("common.error"), { description: errMsg(e) });
    } finally {
      setDiffLoading(false);
    }
  };

  const diffOffsets = useMemo(
    () => new Set((diffResult?.diffs ?? []).map((d) => d.offset)),
    [diffResult],
  );

  const jumpToOffset = (off: number) => {
    const aligned = Math.floor(off / 16) * 16;
    void loadChunk(aligned);
  };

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
      jumpToOffset(target);
    }
  };

  const totalSize = chunk?.totalSize ?? 0;
  const bytes = chunk?.bytes ?? [];

  // Découpe en lignes de 16 octets
  const rows: Array<{
    off: number;
    hex1: Array<{ hex: string; changed: boolean }>;
    hex2: Array<{ hex: string; changed: boolean }>;
    ascii: string;
  }> = [];
  for (let i = 0; i < bytes.length; i += 16) {
    const rowBytes = bytes.slice(i, i + 16);
    const mapped = rowBytes.map((b, idx) => ({
      hex: b.toString(16).toUpperCase().padStart(2, "0"),
      changed: diffOffsets.has(offset + i + idx),
    }));
    const ascii = rowBytes
      .map((b) => (b >= 32 && b <= 126 ? String.fromCharCode(b) : "."))
      .join("");
    rows.push({ off: offset + i, hex1: mapped.slice(0, 8), hex2: mapped.slice(8, 16), ascii });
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

        <div className="flex flex-wrap items-center gap-2">
          {game && backups.length > 0 && (
            <div className="flex items-center gap-1.5">
              <GitCompare size={13} className="text-accent-soft" />
              <select
                className="field-input h-7 max-w-[200px] py-0 text-xs"
                value={diffBackupId}
                onChange={(e) => void runBinaryDiff(e.target.value)}
                aria-label={t("editor.hexDiffLabel")}
              >
                <option value="">{t("editor.hexDiffNone")}</option>
                {backups.map((b) => (
                  <option key={b.id} value={b.id}>
                    {formatDateTime(b.createdAt)} · {b.label}
                  </option>
                ))}
              </select>
            </div>
          )}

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

      {checksums && (
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-ink/10 bg-surface/40 px-4 py-1.5 text-[11px] font-mono text-fg-muted">
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <span>CRC32: <strong className="text-fg-soft">{checksums.crc32}</strong></span>
            <span>Adler32: <strong className="text-fg-soft">{checksums.adler32}</strong></span>
            <span title={checksums.md5}>MD5: <strong className="text-fg-soft">{checksums.md5.slice(0, 12)}…</strong></span>
            <span title={checksums.sha256}>SHA256: <strong className="text-fg-soft">{checksums.sha256.slice(0, 12)}…</strong></span>
          </div>
          {checksums.isFromsoftBnd4 && (
            <Button variant="glass" size="sm" className="h-6 text-[11px] font-sans gap-1" disabled={repairBusy} onClick={() => void handleRepairBnd4()}>
              <ShieldCheck size={12} className="text-accent-soft" />
              {t("editor.repairBnd4Btn")} ({checksums.fromsoftSlots})
            </Button>
          )}
        </div>
      )}

      {diffLoading && (
        <div className="border-b border-ink/10 bg-surface/40 px-4 py-1.5 text-xs text-fg-muted">
          {t("common.loading")}
        </div>
      )}

      {diffResult && (
        <div className="border-b border-accent/25 bg-accent/5 px-4 py-2 text-xs space-y-1.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="font-medium text-fg">
              {t("editor.hexDiffSummary", {
                count: diffResult.totalDiffs,
                before: formatBytes(diffResult.beforeSize),
                after: formatBytes(diffResult.afterSize),
              })}
              {diffResult.truncated ? " (+)" : ""}
            </span>
          </div>
          {diffResult.diffs.length > 0 && (
            <div className="flex flex-wrap gap-1 max-h-16 overflow-y-auto">
              {diffResult.diffs.slice(0, 40).map((d) => (
                <button
                  key={d.offset}
                  type="button"
                  onClick={() => jumpToOffset(d.offset)}
                  className="rounded-md border border-accent/30 bg-surface px-1.5 py-0.5 font-mono text-[10px] text-fg hover:bg-accent/15"
                >
                  0x{d.offset.toString(16).toUpperCase()}: {d.before.toString(16).toUpperCase().padStart(2, "0")}→
                  {d.after.toString(16).toUpperCase().padStart(2, "0")}
                </button>
              ))}
            </div>
          )}
        </div>
      )}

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
                <span className="tracking-wide flex flex-wrap items-center">
                  <span className="inline-flex gap-1">
                    {r.hex1.map((cell, idx) => (
                      <span
                        key={idx}
                        className={cn(
                          cell.changed ? "rounded bg-amber-500/25 px-0.5 text-amber-500 font-bold" : "text-fg-soft",
                        )}
                      >
                        {cell.hex}
                      </span>
                    ))}
                  </span>
                  <span className="text-fg-faint mx-2">|</span>
                  <span className="inline-flex gap-1">
                    {r.hex2.map((cell, idx) => (
                      <span
                        key={idx}
                        className={cn(
                          cell.changed ? "rounded bg-amber-500/25 px-0.5 text-amber-500 font-bold" : "text-fg-soft",
                        )}
                      >
                        {cell.hex}
                      </span>
                    ))}
                  </span>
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
