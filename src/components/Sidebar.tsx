import { motion } from "framer-motion";
import { Archive, Gamepad2, LayoutDashboard, Moon, PencilLine, Settings, Sun, Vault } from "lucide-react";
import { useApp, type Page } from "@/lib/store";
import { LANGUAGES, useI18n, type Lang, type TKey } from "@/lib/i18n";
import { useTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";

const ITEMS: { id: Page; label: TKey; icon: typeof Vault }[] = [
  { id: "dashboard", label: "nav.dashboard", icon: LayoutDashboard },
  { id: "games", label: "nav.games", icon: Gamepad2 },
  { id: "backups", label: "nav.backups", icon: Archive },
  { id: "editor", label: "nav.editor", icon: PencilLine },
  { id: "settings", label: "nav.settings", icon: Settings },
];

export function Sidebar() {
  const { page, setPage, games, scanning } = useApp();
  const { t, lang, setLang } = useI18n();
  const { resolved, toggleMode } = useTheme();
  const toggleLabel = resolved === "dark" ? t("sidebar.toLight") : t("sidebar.toDark");
  return (
    <aside className="glass m-3 mr-0 flex w-60 shrink-0 flex-col rounded-2xl p-4">
      <div className="mb-8 flex items-center gap-3 px-2 pt-1">
        <div className="grid h-10 w-10 place-items-center rounded-xl bg-gradient-to-br from-accent to-accent-2 shadow-glow">
          <Vault size={20} className="text-white" />
        </div>
        <span className="font-display text-lg font-semibold tracking-tight">SaveVault</span>
      </div>

      <nav className="flex flex-col gap-1" aria-label={t("nav.aria")}>
        {ITEMS.map(({ id, label, icon: Icon }) => {
          const active = page === id;
          return (
            <button
              key={id}
              onClick={() => setPage(id)}
              aria-current={active ? "page" : undefined}
              className={cn(
                "relative flex items-center gap-3 rounded-xl px-3 py-2.5 text-sm font-medium transition-colors",
                active ? "text-fg" : "text-fg-muted hover:text-fg",
              )}
            >
              {active && (
                <motion.span
                  layoutId="nav-pill"
                  className="absolute inset-0 rounded-xl border border-accent/40 bg-accent/15"
                  transition={{ type: "spring", stiffness: 420, damping: 34 }}
                />
              )}
              <Icon size={18} className={cn("relative", active && "text-accent-soft")} />
              <span className="relative">{t(label)}</span>
            </button>
          );
        })}
      </nav>

      <div className="mt-auto rounded-xl border border-ink/10 bg-well p-3 text-xs text-fg-muted">
        <div className="flex items-center gap-2">
          <span className={cn("h-2 w-2 rounded-full", scanning ? "animate-pulse bg-amber-400" : "bg-accent-2")} />
          {scanning ? t("sidebar.scanning") : t("sidebar.detected", { count: games.filter((g) => !g.missing).length })}
        </div>
        <div className="mt-3 flex items-center gap-2">
          <select
            className="field-input h-8 min-w-0 flex-1 py-0 text-xs"
            value={lang}
            onChange={(e) => setLang(e.target.value as Lang)}
            aria-label={t("sidebar.language")}
            title={t("sidebar.language")}
          >
            {LANGUAGES.map((l) => (
              <option key={l.id} value={l.id}>{l.flag} {l.label}</option>
            ))}
          </select>
          <button
            onClick={toggleMode}
            className="grid h-8 w-8 shrink-0 place-items-center rounded-lg border border-ink/10 bg-ink/[0.06] text-fg-soft transition-colors hover:bg-ink/[0.12] hover:text-fg"
            title={toggleLabel}
            aria-label={toggleLabel}
          >
            {resolved === "dark" ? <Sun size={15} /> : <Moon size={15} />}
          </button>
        </div>
      </div>
    </aside>
  );
}
