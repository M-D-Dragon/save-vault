import { useEffect, useMemo, useState } from "react";
import { Archive, Camera, ExternalLink, Gamepad2, LayoutDashboard, Moon, PencilLine, RefreshCw, Search, Settings, ShieldPlus, Sun } from "lucide-react";
import * as api from "@/lib/api";
import { useApp, type Page } from "@/lib/store";
import { useI18n, type TKey } from "@/lib/i18n";
import { useTheme } from "@/lib/theme";
import { Dialog } from "@/components/ui/dialog";

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

export function CommandPalette({ open, onOpenChange }: Props) {
  const { games, setPage, openEditor, backupGame, rescan } = useApp();
  const { t } = useI18n();
  const { resolved, toggleMode } = useTheme();
  const [query, setQuery] = useState("");

  useEffect(() => {
    if (open) setQuery("");
  }, [open]);

  const navItems: { id: Page; label: string; icon: typeof LayoutDashboard }[] = useMemo(
    () => [
      { id: "dashboard", label: t("nav.dashboard"), icon: LayoutDashboard },
      { id: "games", label: t("nav.games"), icon: Gamepad2 },
      { id: "media", label: t("nav.media"), icon: Camera },
      { id: "backups", label: t("nav.backups"), icon: Archive },
      { id: "editor", label: t("nav.editor"), icon: PencilLine },
      { id: "settings", label: t("nav.settings"), icon: Settings },
    ],
    [t],
  );

  const q = query.trim().toLowerCase();

  const matchedPages = useMemo(
    () => navItems.filter((item) => !q || item.label.toLowerCase().includes(q)),
    [navItems, q],
  );

  const matchedGames = useMemo(
    () =>
      games
        .filter((g) => !g.missing && (!q || g.name.toLowerCase().includes(q) || g.engine.toLowerCase().includes(q)))
        .slice(0, 8),
    [games, q],
  );

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("cmd.title")}
      className="w-[min(620px,94vw)] max-h-[82vh] flex flex-col overflow-hidden"
    >
      <div className="relative mb-3">
        <Search size={15} className="absolute left-3 top-1/2 -translate-y-1/2 text-fg-faint" />
        <input
          className="field-input w-full pl-9 text-sm"
          placeholder={t("cmd.placeholder")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          autoFocus
        />
      </div>

      <div className="flex-1 overflow-y-auto space-y-4 pr-1">
        {matchedPages.length > 0 && (
          <div>
            <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-fg-faint">{t("cmd.pages")}</p>
            <div className="grid grid-cols-2 sm:grid-cols-3 gap-1.5">
              {matchedPages.map(({ id, label, icon: Icon }) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => {
                    setPage(id);
                    onOpenChange(false);
                  }}
                  className="flex items-center gap-2 rounded-xl border border-ink/10 bg-well px-3 py-2 text-left text-xs font-medium text-fg-soft hover:border-accent/40 hover:text-fg transition-colors cursor-pointer"
                >
                  <Icon size={14} className="text-accent-soft shrink-0" />
                  <span className="truncate">{label}</span>
                </button>
              ))}
            </div>
          </div>
        )}

        <div>
          <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-fg-faint">{t("cmd.quickActions")}</p>
          <div className="flex flex-wrap gap-1.5">
            <button
              type="button"
              onClick={() => {
                void rescan();
                onOpenChange(false);
              }}
              className="flex items-center gap-1.5 rounded-xl border border-ink/10 bg-well px-3 py-1.5 text-xs text-fg-soft hover:border-accent/40 hover:text-fg cursor-pointer"
            >
              <RefreshCw size={13} className="text-accent-soft" />
              {t("games.rescan")}
            </button>
            <button
              type="button"
              onClick={() => {
                toggleMode();
                onOpenChange(false);
              }}
              className="flex items-center gap-1.5 rounded-xl border border-ink/10 bg-well px-3 py-1.5 text-xs text-fg-soft hover:border-accent/40 hover:text-fg cursor-pointer"
            >
              {resolved === "dark" ? <Sun size={13} className="text-accent-soft" /> : <Moon size={13} className="text-accent-soft" />}
              {resolved === "dark" ? t("sidebar.toLight") : t("sidebar.toDark")}
            </button>
          </div>
        </div>

        {matchedGames.length > 0 && (
          <div>
            <p className="mb-1.5 text-[11px] font-semibold uppercase tracking-wider text-fg-faint">{t("nav.games")}</p>
            <div className="divide-y divide-ink/5 rounded-xl border border-ink/10 bg-well overflow-hidden">
              {matchedGames.map((g) => (
                <div key={g.id} className="flex items-center justify-between gap-2 px-3 py-2 hover:bg-ink/[0.04]">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-medium text-fg">{g.name}</p>
                    <p className="truncate text-[11px] text-fg-faint">
                      {t(`launcher.${g.launcher}` as TKey)} · {t(`engine.${g.engine}` as TKey)}
                    </p>
                  </div>
                  <div className="flex items-center gap-1 shrink-0">
                    <button
                      type="button"
                      onClick={() => {
                        void backupGame(g);
                        onOpenChange(false);
                      }}
                      className="rounded-lg border border-ink/10 px-2 py-1 text-[11px] text-fg-soft hover:border-accent/40 hover:text-fg flex items-center gap-1 cursor-pointer"
                      title={t("common.backup")}
                    >
                      <ShieldPlus size={12} className="text-accent-soft" />
                      {t("common.backup")}
                    </button>
                    {g.editableCount > 0 && (
                      <button
                        type="button"
                        onClick={() => {
                          openEditor(g.id);
                          onOpenChange(false);
                        }}
                        className="rounded-lg border border-ink/10 px-2 py-1 text-[11px] text-fg-soft hover:border-accent/40 hover:text-fg flex items-center gap-1 cursor-pointer"
                        title={t("card.edit")}
                      >
                        <PencilLine size={12} />
                        {t("card.edit")}
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => {
                        void api.openSaveFolder(g.savePath);
                        onOpenChange(false);
                      }}
                      className="rounded-lg p-1.5 text-fg-muted hover:bg-ink/10 hover:text-fg cursor-pointer"
                      title={t("card.openFolder")}
                      aria-label={t("card.openFolder")}
                    >
                      <ExternalLink size={12} />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          </div>
        )}
      </div>
    </Dialog>
  );
}
