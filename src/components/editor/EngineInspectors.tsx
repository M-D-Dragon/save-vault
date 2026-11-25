import { useCallback, useEffect, useMemo, useState } from "react";
import { AlertTriangle, Box, CheckCircle2, Copy, Cpu, RefreshCw, ShieldCheck, Wrench } from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { cn, errMsg } from "@/lib/utils";
import { formatBytes, useI18n } from "@/lib/i18n";
import { Button } from "@/components/ui/button";
import { FieldRow } from "./FieldRow";

const keyOf = (path: string[]) => JSON.stringify(path);

interface FieldsInspectorProps {
  doc: api.SaveDocument;
  edits: Record<string, unknown>;
  onEdit: (path: string[], value: unknown) => void;
  onReset: (path: string[]) => void;
}

const fieldLabelOf = (f: api.Field) =>
  f.path.length > 1 ? f.path.slice(1).join(" › ") : f.path[0] || "";

/**
 * Inspecteur visuel dédié aux sauvegardes Unreal Engine GVAS / Palworld (.sav).
 * Regroupe les propriétés par structure/tableau UE et met en évidence les types natifs.
 */
export function UnrealGvasInspector({ doc, edits, onEdit, onReset }: FieldsInspectorProps) {
  const { t } = useI18n();
  const [groupFilter, setGroupFilter] = useState<string>("all");

  const { groups, counts } = useMemo(() => {
    const map = new Map<string, api.Field[]>();
    for (const f of doc.fields) {
      const root = f.path[0] || "Root";
      const arr = map.get(root) ?? [];
      arr.push(f);
      map.set(root, arr);
    }
    const entries = [...map.entries()].sort((a, b) => b[1].length - a[1].length);
    return {
      groups: entries,
      counts: {
        total: doc.fields.length,
        numbers: doc.fields.filter((f) => f.kind === "number").length,
        bools: doc.fields.filter((f) => f.kind === "boolean").length,
        structs: entries.length,
      },
    };
  }, [doc.fields]);

  const visibleGroups = groupFilter === "all" ? groups : groups.filter(([k]) => k === groupFilter);

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-ink/10 bg-well/60 p-3">
        <div className="flex items-center gap-2 text-xs">
          <Box size={15} className="text-accent-soft" />
          <span className="font-semibold text-fg">{t("inspector.ueTitle")}</span>
          <span className="text-fg-muted">
            · {counts.structs} {t("inspector.groups")} · {counts.numbers} {t("editor.filterNumbers")} · {counts.bools} {t("editor.filterBooleans")}
          </span>
        </div>
        <select
          className="field-input h-8 w-auto min-w-[160px] py-0 text-xs"
          value={groupFilter}
          onChange={(e) => setGroupFilter(e.target.value)}
        >
          <option value="all">{t("inspector.allGroups")} ({groups.length})</option>
          {groups.slice(0, 40).map(([g, list]) => (
            <option key={g} value={g}>{g} ({list.length})</option>
          ))}
        </select>
      </div>

      {doc.partial && (
        <div className="flex items-center gap-2 rounded-xl border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-300">
          <AlertTriangle size={14} className="shrink-0" />
          <span>{t("inspector.partialNote")}</span>
        </div>
      )}

      <div className="space-y-3">
        {visibleGroups.slice(0, 60).map(([root, list]) => (
          <div key={root} className="rounded-2xl border border-ink/10 bg-well/40 p-3 space-y-2">
            <div className="flex items-center justify-between">
              <span className="font-mono text-xs font-semibold text-accent-soft">{root}</span>
              <span className="rounded bg-ink/10 px-2 py-0.5 text-[10px] font-mono text-fg-muted">{list.length}</span>
            </div>
            <div className="space-y-1.5">
              {list.slice(0, 80).map((f) => {
                const k = keyOf(f.path);
                const val = k in edits ? edits[k] : f.value;
                return (
                  <FieldRow
                    key={k}
                    field={f}
                    label={fieldLabelOf(f)}
                    current={val}
                    changed={k in edits && val !== f.value}
                    onChange={(v) => onEdit(f.path, v)}
                    onReset={() => onReset(f.path)}
                  />
                );
              })}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

/**
 * Inspecteur visuel Unity Easy Save 3 (.es3) & BinaryFormatter (NRBF).
 * Filtre les métadonnées `__type` d'ES3 et isole les valeurs modifiables.
 */
export function UnityEs3Inspector({ doc, edits, onEdit, onReset }: FieldsInspectorProps) {
  const { t } = useI18n();
  const [hideTypes, setHideTypes] = useState(true);

  const visibleFields = useMemo(() => {
    return doc.fields.filter((f) => {
      if (hideTypes && f.path[f.path.length - 1] === "__type") return false;
      return true;
    });
  }, [doc.fields, hideTypes]);

  const sections = useMemo(() => {
    const map = new Map<string, { typeName?: string; items: api.Field[] }>();
    for (const f of visibleFields) {
      const root = f.path[0] || "PlayerPrefs";
      const cur = map.get(root) ?? { items: [] };
      cur.items.push(f);
      map.set(root, cur);
    }
    for (const f of doc.fields) {
      if (f.path[f.path.length - 1] === "__type" && typeof f.value === "string") {
        const root = f.path[0];
        const cur = map.get(root);
        if (cur && !cur.typeName) cur.typeName = f.value.split(",")[0];
      }
    }
    return [...map.entries()];
  }, [doc.fields, visibleFields]);

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-ink/10 bg-well/60 p-3">
        <div className="flex items-center gap-2 text-xs">
          <Cpu size={15} className="text-accent-soft" />
          <span className="font-semibold text-fg">{t("inspector.unityTitle")}</span>
          <span className="text-fg-muted">· {sections.length} {t("inspector.groups")}</span>
        </div>
        <label className="inline-flex items-center gap-2 text-xs text-fg-muted cursor-pointer">
          <input
            type="checkbox"
            checked={hideTypes}
            onChange={(e) => setHideTypes(e.target.checked)}
            className="accent-accent"
          />
          <span>{t("inspector.hideEs3Types")}</span>
        </label>
      </div>

      <div className="space-y-3">
        {sections.slice(0, 60).map(([root, sec]) => (
          <div key={root} className="rounded-2xl border border-ink/10 bg-well/40 p-3 space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-mono text-xs font-semibold text-fg">{root}</span>
              {sec.typeName && (
                <span className="rounded-lg border border-accent/25 bg-accent/10 px-2 py-0.5 font-mono text-[10px] text-accent-soft">
                  {sec.typeName}
                </span>
              )}
            </div>
            <div className="space-y-1.5">
              {sec.items.slice(0, 60).map((f) => {
                const k = keyOf(f.path);
                const val = k in edits ? edits[k] : f.value;
                return (
                  <FieldRow
                    key={k}
                    field={f}
                    label={fieldLabelOf(f)}
                    current={val}
                    changed={k in edits && val !== f.value}
                    onChange={(v) => onEdit(f.path, v)}
                    onReset={() => onReset(f.path)}
                  />
                );
              })}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

/**
 * Inspecteur visuel Godot Engine (.tres / .cfg / INI de scène ou ConfigFile).
 */
export function GodotInspector({ doc, edits, onEdit, onReset }: FieldsInspectorProps) {
  const { t } = useI18n();
  const sections = useMemo(() => {
    const map = new Map<string, api.Field[]>();
    for (const f of doc.fields) {
      const sec = f.path[0] || "global";
      const arr = map.get(sec) ?? [];
      arr.push(f);
      map.set(sec, arr);
    }
    return [...map.entries()];
  }, [doc.fields]);

  return (
    <div className="space-y-4">
      <div className="flex items-center gap-2 rounded-2xl border border-ink/10 bg-well/60 p-3 text-xs">
        <Cpu size={15} className="text-accent-soft" />
        <span className="font-semibold text-fg">{t("inspector.godotTitle")}</span>
        <span className="text-fg-muted">· {sections.length} {t("inspector.groups")} · {doc.fields.length} {t("editor.tabFields").toLowerCase()}</span>
      </div>
      <div className="space-y-3">
        {sections.map(([sec, items]) => (
          <div key={sec} className="rounded-2xl border border-ink/10 bg-well/40 p-3 space-y-2">
            <div className="font-mono text-xs font-semibold text-accent-soft">[{sec}]</div>
            <div className="space-y-1.5">
              {items.slice(0, 80).map((f) => {
                const k = keyOf(f.path);
                const val = k in edits ? edits[k] : f.value;
                return (
                  <FieldRow
                    key={k}
                    field={f}
                    label={fieldLabelOf(f)}
                    current={val}
                    changed={k in edits && val !== f.value}
                    onChange={(v) => onEdit(f.path, v)}
                    onReset={() => onReset(f.path)}
                  />
                );
              })}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

/**
 * Inspecteur dédié aux archives FromSoftware (.sl2 / .sl3 / .co2 — Elden Ring, Dark Souls).
 * Affiche les empreintes CRC32/Adler32/MD5/SHA et permet de réparer les sommes BND4.
 */
export function FromSoftInspector({ path, onRepaired }: { path: string; onRepaired?: () => void }) {
  const { t } = useI18n();
  const [report, setReport] = useState<api.ChecksumReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [repairing, setRepairing] = useState(false);

  const loadReport = useCallback(async () => {
    setBusy(true);
    try {
      setReport(await api.fileChecksums(path));
    } catch (e) {
      toast.error(t("editor.saveFailed"), { description: errMsg(e) });
    } finally {
      setBusy(false);
    }
  }, [path, t]);

  useEffect(() => {
    void loadReport();
  }, [loadReport]);

  const handleRepair = async () => {
    setRepairing(true);
    try {
      const updated = await api.repairFromsoftChecksums(path);
      toast.success(t("inspector.bnd4Repaired", { count: updated }));
      await loadReport();
      onRepaired?.();
    } catch (e) {
      toast.error(t("editor.saveFailed"), { description: errMsg(e) });
    } finally {
      setRepairing(false);
    }
  };

  const copyHash = (label: string, hash: string) => {
    void navigator.clipboard.writeText(hash);
    toast.success(`${label}: ${hash.slice(0, 12)}…`);
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-ink/10 bg-well/60 p-4">
        <div className="flex items-start gap-3">
          <ShieldCheck size={20} className="mt-0.5 text-accent-soft shrink-0" />
          <div>
            <h3 className="text-sm font-semibold text-fg">{t("inspector.fromsoftTitle")}</h3>
            <p className="text-xs text-fg-muted mt-0.5">{t("inspector.fromsoftDesc")}</p>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Button variant="glass" size="sm" onClick={() => void loadReport()} disabled={busy}>
            <RefreshCw size={13} className={cn(busy && "animate-spin")} />
            {t("games.rescan")}
          </Button>
          {report?.isFromsoftBnd4 && (
            <Button variant="primary" size="sm" onClick={() => void handleRepair()} disabled={repairing}>
              <Wrench size={13} />
              {t("inspector.repairBnd4")}
            </Button>
          )}
        </div>
      </div>

      {report && (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          <div className="rounded-2xl border border-ink/10 bg-well/40 p-3.5 space-y-2 text-xs">
            <div className="flex items-center justify-between">
              <span className="text-fg-muted">Format BND4</span>
              <span className={cn("inline-flex items-center gap-1 font-medium", report.isFromsoftBnd4 ? "text-emerald-400" : "text-fg-muted")}>
                {report.isFromsoftBnd4 && <CheckCircle2 size={13} />}
                {report.isFromsoftBnd4 ? `${report.fromsoftSlots} slots` : "Non BND4"}
              </span>
            </div>
            <div className="flex items-center justify-between">
              <span className="text-fg-muted">{t("decrypt.size")}</span>
              <span className="font-mono text-fg">{formatBytes(report.sizeBytes)}</span>
            </div>
            {(
              [
                ["CRC32", report.crc32],
                ["Adler32", report.adler32],
              ] as const
            ).map(([lbl, val]) => (
              <div key={lbl} className="flex items-center justify-between">
                <span className="text-fg-muted">{lbl}</span>
                <button
                  type="button"
                  onClick={() => copyHash(lbl, val)}
                  className="inline-flex items-center gap-1 font-mono text-fg hover:text-accent-soft cursor-pointer"
                >
                  {val} <Copy size={11} />
                </button>
              </div>
            ))}
          </div>

          <div className="rounded-2xl border border-ink/10 bg-well/40 p-3.5 space-y-2 text-xs">
            {(
              [
                ["MD5", report.md5],
                ["SHA-1", report.sha1],
                ["SHA-256", report.sha256],
              ] as const
            ).map(([lbl, val]) => (
              <div key={lbl} className="space-y-0.5">
                <span className="text-[11px] text-fg-faint">{lbl}</span>
                <button
                  type="button"
                  onClick={() => copyHash(lbl, val)}
                  className="flex w-full items-center justify-between gap-2 rounded-lg bg-surface/60 px-2 py-1 font-mono text-[11px] text-fg hover:text-accent-soft cursor-pointer"
                >
                  <span className="truncate">{val}</span>
                  <Copy size={11} className="shrink-0" />
                </button>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
