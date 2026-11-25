import { useCallback, useEffect, useState } from "react";
import { ChevronLeft, ChevronRight, Database, Key, RefreshCw, Search, Table2 } from "lucide-react";
import * as api from "@/lib/api";
import { cn, errMsg } from "@/lib/utils";
import { useI18n } from "@/lib/i18n";
import { Button } from "@/components/ui/button";

export type SqlEditMap = Record<string, api.SqliteCellEdit>;

export const sqlEditKey = (table: string, rowid: number, column: string) =>
  `${table}\0${rowid}\0${column}`;

interface Props {
  path: string;
  edits: SqlEditMap;
  onEdits: (next: SqlEditMap) => void;
}

const PAGE_SIZE = 50;

function parseCellInput(raw: string, colType: string, original: unknown): unknown {
  const trimmed = raw.trim();
  if (trimmed.toUpperCase() === "NULL" && raw === "NULL") return null;
  const upperType = colType.toUpperCase();
  if (typeof original === "number" || upperType.includes("INT") || upperType.includes("REAL") || upperType.includes("FLOAT") || upperType.includes("DOUBLE") || upperType.includes("NUM")) {
    if (trimmed === "") return null;
    if (/^-?\d+$/.test(trimmed)) {
      const n = Number(trimmed);
      if (Number.isSafeInteger(n)) return n;
    }
    if (/^-?\d+(\.\d+)?$/.test(trimmed)) {
      const f = Number(trimmed);
      if (Number.isFinite(f)) return f;
    }
  }
  if (typeof original === "boolean" || upperType.includes("BOOL")) {
    if (trimmed.toLowerCase() === "true") return true;
    if (trimmed.toLowerCase() === "false") return false;
  }
  return raw;
}

function formatCellValue(v: unknown): string {
  if (v === null || v === undefined) return "NULL";
  if (typeof v === "string") return v;
  if (typeof v === "number" || typeof v === "boolean") return String(v);
  return JSON.stringify(v);
}

export function SqliteInspector({ path, edits, onEdits }: Props) {
  const { t } = useI18n();
  const [tables, setTables] = useState<api.SqliteTableInfo[]>([]);
  const [selectedTable, setSelectedTable] = useState<string>("");
  const [pageData, setPageData] = useState<api.SqliteTablePage | null>(null);
  const [search, setSearch] = useState("");
  const [page, setPage] = useState(0);
  const [loadingTables, setLoadingTables] = useState(false);
  const [loadingRows, setLoadingRows] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const loadTables = useCallback(async () => {
    setLoadingTables(true);
    setError(null);
    try {
      const list = await api.sqliteListTables(path);
      setTables(list);
      setSelectedTable((prev) => (list.some((tb) => tb.name === prev) ? prev : list[0]?.name ?? ""));
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoadingTables(false);
    }
  }, [path]);

  useEffect(() => {
    void loadTables();
  }, [loadTables]);

  const loadRows = useCallback(async () => {
    if (!selectedTable) {
      setPageData(null);
      return;
    }
    setLoadingRows(true);
    setError(null);
    try {
      const res = await api.sqliteReadTable(path, selectedTable, search.trim() || undefined, page, PAGE_SIZE);
      setPageData(res);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setLoadingRows(false);
    }
  }, [path, selectedTable, search, page]);

  useEffect(() => {
    void loadRows();
  }, [loadRows]);

  const handleCellChange = (row: api.SqliteRow, col: api.SqliteColumn, raw: string, original: unknown) => {
    if (!selectedTable) return;
    const key = sqlEditKey(selectedTable, row.rowid, col.name);
    const parsed = parseCellInput(raw, col.colType, original);
    const next = { ...edits };
    if (Object.is(parsed, original) || formatCellValue(parsed) === formatCellValue(original)) {
      delete next[key];
    } else {
      next[key] = { table: selectedTable, rowid: row.rowid, column: col.name, value: parsed };
    }
    onEdits(next);
  };

  const totalPages = pageData ? Math.max(1, Math.ceil(pageData.totalRows / pageData.pageSize)) : 1;

  return (
    <div className="flex h-full min-h-[420px] flex-col lg:flex-row gap-3">
      {/* Liste des tables */}
      <aside className="w-full lg:w-56 shrink-0 rounded-2xl border border-ink/10 bg-well/60 p-2.5 flex flex-col gap-1.5">
        <div className="flex items-center justify-between px-1.5 py-1">
          <div className="flex items-center gap-1.5 text-xs font-semibold text-fg-soft">
            <Database size={13} className="text-accent-soft" />
            <span>{t("sqlite.tables")}</span>
          </div>
          <button
            type="button"
            onClick={() => void loadTables()}
            disabled={loadingTables}
            className="rounded p-1 text-fg-muted hover:text-fg"
            title={t("games.rescan")}
          >
            <RefreshCw size={12} className={loadingTables ? "animate-spin" : ""} />
          </button>
        </div>
        <div className="flex lg:flex-col gap-1 overflow-x-auto lg:overflow-y-auto max-h-60 lg:max-h-[460px]">
          {tables.length === 0 ? (
            <p className="px-2 py-3 text-xs text-fg-faint">{t("sqlite.noTables")}</p>
          ) : (
            tables.map((tb) => {
              const active = tb.name === selectedTable;
              const pendingForTable = Object.values(edits).filter((e) => e.table === tb.name).length;
              return (
                <button
                  key={tb.name}
                  type="button"
                  onClick={() => {
                    setSelectedTable(tb.name);
                    setPage(0);
                  }}
                  className={cn(
                    "flex items-center justify-between gap-2 rounded-xl px-2.5 py-1.5 text-left text-xs transition-colors shrink-0 lg:w-full cursor-pointer",
                    active ? "bg-accent/15 text-accent-soft font-medium border border-accent/25" : "text-fg-muted hover:bg-ink/5 hover:text-fg",
                  )}
                >
                  <span className="flex items-center gap-1.5 truncate">
                    <Table2 size={12} className="shrink-0" />
                    <span className="truncate font-mono">{tb.name}</span>
                  </span>
                  <span className="shrink-0 flex items-center gap-1">
                    {pendingForTable > 0 && (
                      <span className="rounded bg-amber-500/20 px-1 text-[10px] font-mono text-amber-400">
                        {pendingForTable}
                      </span>
                    )}
                    <span className="text-[10px] text-fg-faint tabular-nums">{tb.rowCount}</span>
                  </span>
                </button>
              );
            })
          )}
        </div>
      </aside>

      {/* Grille des lignes */}
      <div className="min-w-0 flex-1 flex flex-col rounded-2xl border border-ink/10 bg-well/40 overflow-hidden">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-ink/10 px-3 py-2">
          <div className="relative flex-1 min-w-[180px] max-w-xs">
            <Search size={13} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-fg-faint" />
            <input
              className="field-input h-8 pl-8 text-xs"
              placeholder={t("sqlite.searchPh")}
              value={search}
              onChange={(e) => {
                setSearch(e.target.value);
                setPage(0);
              }}
            />
          </div>
          {pageData && (
            <div className="flex items-center gap-2 text-xs text-fg-muted tabular-nums">
              <span>{t("sqlite.rowsCount", { count: pageData.totalRows })}</span>
              <div className="flex items-center gap-1">
                <Button variant="ghost" size="icon" className="h-7 w-7" disabled={page === 0 || loadingRows} onClick={() => setPage((p) => Math.max(0, p - 1))}>
                  <ChevronLeft size={14} />
                </Button>
                <span>
                  {page + 1} / {totalPages}
                </span>
                <Button variant="ghost" size="icon" className="h-7 w-7" disabled={page + 1 >= totalPages || loadingRows} onClick={() => setPage((p) => p + 1)}>
                  <ChevronRight size={14} />
                </Button>
              </div>
            </div>
          )}
        </div>

        {error && (
          <div className="m-3 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-400">
            {error}
          </div>
        )}

        <div className="flex-1 overflow-auto">
          {!pageData || pageData.rows.length === 0 ? (
            <p className="p-6 text-center text-xs text-fg-muted">
              {loadingRows ? t("common.loading") : t("sqlite.emptyRows")}
            </p>
          ) : (
            <table className="w-full border-collapse text-xs">
              <thead className="sticky top-0 z-10 bg-surface/95 backdrop-blur border-b border-ink/10">
                <tr>
                  <th className="px-2.5 py-2 text-left font-mono text-[11px] font-semibold text-fg-faint border-r border-ink/5 w-14">
                    rowid
                  </th>
                  {pageData.columns.map((col) => (
                    <th key={col.name} className="px-2.5 py-2 text-left font-medium text-fg-soft border-r border-ink/5 whitespace-nowrap">
                      <div className="flex items-center gap-1">
                        {col.pk && <Key size={11} className="text-amber-400 shrink-0" />}
                        <span className="font-mono">{col.name}</span>
                        <span className="text-[10px] font-normal text-fg-faint">{col.colType || "ANY"}</span>
                      </div>
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {pageData.rows.map((row) => (
                  <tr key={row.rowid} className="border-b border-ink/5 hover:bg-ink/[0.03]">
                    <td className="px-2.5 py-1.5 font-mono text-[11px] text-fg-faint border-r border-ink/5 tabular-nums">
                      {row.rowid}
                    </td>
                    {pageData.columns.map((col, ci) => {
                      const original = row.values[ci];
                      const key = sqlEditKey(pageData.table, row.rowid, col.name);
                      const pendingEdit = edits[key];
                      const currentVal = pendingEdit ? pendingEdit.value : original;
                      const isBlob = typeof original === "string" && original.startsWith("<BLOB ");
                      return (
                        <td
                          key={col.name}
                          className={cn(
                            "p-1 border-r border-ink/5 min-w-[110px]",
                            pendingEdit && "bg-accent/10",
                          )}
                        >
                          {isBlob ? (
                            <span className="block px-1.5 py-1 font-mono text-[11px] text-fg-faint">{String(original)}</span>
                          ) : (
                            <input
                              className={cn(
                                "w-full rounded px-1.5 py-1 font-mono text-xs bg-transparent focus:bg-well focus:outline-none focus:ring-1 focus:ring-accent/50",
                                currentVal === null ? "text-fg-faint italic" : "text-fg",
                                pendingEdit && "text-accent-soft font-semibold",
                              )}
                              defaultValue={formatCellValue(currentVal)}
                              key={`${row.rowid}-${col.name}-${pendingEdit ? "edited" : "clean"}-${formatCellValue(original)}`}
                              onBlur={(e) => handleCellChange(row, col, e.target.value, original)}
                            />
                          )}
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      </div>
    </div>
  );
}
