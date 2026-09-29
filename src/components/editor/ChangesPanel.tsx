import { Camera, GitCompare, RefreshCw, RotateCcw, Undo2 } from "lucide-react";
import type { BackupInfo, FieldDiff } from "@/lib/api";
import { backupLabel, formatDateTime, useI18n } from "@/lib/i18n";
import { Button } from "@/components/ui/button";

export interface PendingChange {
  key: string;
  path: string[];
  before: unknown;
  after: unknown;
}

const show = (v: unknown) => (v === null || v === undefined ? "—" : typeof v === "string" ? `"${v}"` : String(v));

export function DiffList({ items, empty }: { items: FieldDiff[]; empty: string }) {
  if (items.length === 0) return <p className="px-2 py-3 text-sm text-fg-faint">{empty}</p>;
  return (
    <ul className="divide-y divide-ink/5">
      {items.map((d) => (
        <li key={JSON.stringify(d.path)} className="flex items-center gap-3 px-2 py-2 text-sm">
          <span className="min-w-0 flex-1 truncate text-fg-soft" title={d.path.join(" › ")}>{d.path.join(" › ")}</span>
          <span className="tabular-nums text-rose-600 dark:text-rose-300/90">{show(d.before)}</span>
          <span className="text-fg-faint">→</span>
          <span className="tabular-nums text-emerald-600 dark:text-emerald-300">{show(d.after)}</span>
        </li>
      ))}
    </ul>
  );
}

interface Props {
  pending: PendingChange[];
  onRevert: (key: string) => void;
  onRevertAll: () => void;
  snapshotTaken: boolean;
  snapshotDiff: FieldDiff[];
  onSnapshot: () => void;
  onReload: () => void;
  backups: BackupInfo[];
  canCompareBackups: boolean;
  backupId: string;
  onPickBackup: (id: string) => void;
  backupDiff: FieldDiff[] | null;
  comparing: boolean;
}

export function ChangesPanel(p: Props) {
  const { t } = useI18n();
  return (
    <div className="space-y-5">
      <section>
        <div className="mb-1 flex items-center justify-between px-2">
          <h3 className="font-display text-sm font-semibold">{t("changes.pending")}</h3>
          {p.pending.length > 0 && (
            <Button variant="ghost" size="sm" onClick={p.onRevertAll}><Undo2 size={14} /> {t("changes.revertAll")}</Button>
          )}
        </div>
        {p.pending.length === 0 ? (
          <p className="px-2 py-3 text-sm text-fg-faint">{t("changes.none")}</p>
        ) : (
          <ul className="divide-y divide-ink/5">
            {p.pending.map((c) => (
              <li key={c.key} className="flex items-center gap-3 px-2 py-2 text-sm">
                <span className="min-w-0 flex-1 truncate text-fg-soft" title={c.path.join(" › ")}>{c.path.join(" › ")}</span>
                <span className="tabular-nums text-rose-600 dark:text-rose-300/90">{show(c.before)}</span>
                <span className="text-fg-faint">→</span>
                <span className="tabular-nums text-emerald-600 dark:text-emerald-300">{show(c.after)}</span>
                <button onClick={() => p.onRevert(c.key)} className="text-fg-faint hover:text-fg" aria-label={t("changes.revertOne")}>
                  <RotateCcw size={14} />
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="rounded-xl border border-ink/10 bg-well p-3">
        <div className="mb-1 flex items-center justify-between gap-3">
          <div>
            <h3 className="font-display text-sm font-semibold">{t("changes.snapTitle")}</h3>
            <p className="text-xs text-fg-faint">
              {t("changes.snapDesc")}
            </p>
          </div>
          <div className="flex shrink-0 gap-2">
            <Button variant="glass" size="sm" onClick={p.onSnapshot}><Camera size={14} /> {p.snapshotTaken ? t("changes.snapshotNew") : t("changes.snapshot")}</Button>
            <Button variant="glass" size="sm" onClick={p.onReload}><RefreshCw size={14} /> {t("changes.reload")}</Button>
          </div>
        </div>
        {p.snapshotTaken && <DiffList items={p.snapshotDiff} empty={t("changes.snapEmpty")} />}
      </section>

      {p.canCompareBackups && (
        <section className="rounded-xl border border-ink/10 bg-well p-3">
          <div className="mb-2 flex items-center gap-3">
            <GitCompare size={16} className="text-accent-soft" />
            <h3 className="mr-auto font-display text-sm font-semibold">{t("changes.compare")}</h3>
            <select
              className="field-input w-64"
              value={p.backupId}
              onChange={(e) => p.onPickBackup(e.target.value)}
              aria-label={t("changes.pickBackupAria")}
            >
              <option value="">{t("changes.pickBackup")}</option>
              {p.backups.map((b) => (
                <option key={b.id} value={b.id}>{formatDateTime(b.createdAt)} · {backupLabel(b.label)}</option>
              ))}
            </select>
          </div>
          {p.comparing && <p className="px-2 py-3 text-sm text-fg-muted">{t("changes.comparing")}</p>}
          {p.backupDiff && !p.comparing && <DiffList items={p.backupDiff} empty={t("changes.compareEmpty")} />}
        </section>
      )}
    </div>
  );
}
