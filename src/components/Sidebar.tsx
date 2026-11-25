import { motion, AnimatePresence } from "framer-motion";
import { Archive, Camera, Gamepad2, LayoutDashboard, Moon, PencilLine, Search, Settings, Sun, Vault, X } from "lucide-react";
import { useApp, type Page } from "@/lib/store";
import { LANGUAGES, useI18n, type Lang, type TKey } from "@/lib/i18n";
import { useTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";

const ITEMS: { id: Page; label: TKey; icon: typeof Vault }[] = [
  { id: "dashboard", label: "nav.dashboard", icon: LayoutDashboard },
  { id: "games", label: "nav.games", icon: Gamepad2 },
  { id: "media", label: "nav.media", icon: Camera },
  { id: "backups", label: "nav.backups", icon: Archive },
  { id: "editor", label: "nav.editor", icon: PencilLine },
  { id: "settings", label: "nav.settings", icon: Settings },
];

interface SidebarProps {
  mobileOpen?: boolean;
  onCloseMobile?: () => void;
  onOpenPalette?: () => void;
}

export function Sidebar({ mobileOpen = false, onCloseMobile, onOpenPalette }: SidebarProps) {
  const { page, setPage, games, scanning } = useApp();
  const { t, lang, setLang } = useI18n();
  const { resolved, toggleMode } = useTheme();
  const toggleLabel = resolved === "dark" ? t("sidebar.toLight") : t("sidebar.toDark");

  const navContent = (isMobile: boolean) => (
    <>
      <div className="mb-6 flex items-center justify-between px-2 pt-1">
        <div className="flex items-center gap-3">
          <div className="grid h-10 w-10 place-items-center rounded-xl bg-gradient-to-br from-accent to-accent-2 shadow-glow">
            <Vault size={20} className="text-white" />
          </div>
          <span className="font-display text-lg font-semibold tracking-tight">SaveVault</span>
        </div>
        {isMobile && (
          <button
            onClick={onCloseMobile}
            className="rounded-lg p-1.5 text-fg-muted hover:bg-ink/10 hover:text-fg transition-colors"
            aria-label={t("common.close")}
          >
            <X size={20} />
          </button>
        )}
      </div>

      <nav className="flex flex-col gap-1.5" aria-label={t("nav.aria")}>
        {onOpenPalette && (
          <button
            type="button"
            onClick={() => {
              onOpenPalette();
              if (isMobile) onCloseMobile?.();
            }}
            className="mb-1.5 flex items-center justify-between gap-2 rounded-xl border border-ink/10 bg-well/80 px-3 py-2 text-xs text-fg-muted transition-colors hover:border-accent/40 hover:text-fg cursor-pointer"
          >
            <span className="flex items-center gap-2 truncate">
              <Search size={14} className="text-accent-soft shrink-0" />
              <span className="truncate">{t("cmd.quickBtn")}</span>
            </span>
            <kbd className="rounded border border-ink/15 bg-surface px-1.5 py-0.5 font-mono text-[10px] text-fg-faint">
              Ctrl+K
            </kbd>
          </button>
        )}
        {ITEMS.map(({ id, label, icon: Icon }) => {
          const active = page === id;
          return (
            <button
              key={id}
              onClick={() => {
                setPage(id);
                if (isMobile) onCloseMobile?.();
              }}
              aria-current={active ? "page" : undefined}
              className={cn(
                "relative flex items-center gap-3 rounded-xl px-3.5 py-2.5 text-sm font-medium transition-all duration-200 cursor-pointer",
                active ? "text-fg" : "text-fg-muted hover:text-fg hover:bg-ink/[0.04]",
              )}
            >
              {active && !isMobile && (
                <motion.span
                  layoutId="nav-pill"
                  className="absolute inset-0 rounded-xl border border-accent/40 bg-gradient-to-r from-accent/20 via-accent/10 to-transparent shadow-sm"
                  transition={{ type: "spring", stiffness: 420, damping: 34 }}
                >
                  <span className="absolute left-0 top-2 bottom-2 w-1 rounded-r-full bg-accent-soft shadow-glow" />
                </motion.span>
              )}
              {active && isMobile && (
                <span className="absolute inset-0 rounded-xl border border-accent/40 bg-accent/15">
                  <span className="absolute left-0 top-2 bottom-2 w-1 rounded-r-full bg-accent-soft" />
                </span>
              )}
              <Icon size={18} className={cn("relative transition-colors", active && "text-accent-soft")} />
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
    </>
  );

  return (
    <>
      {/* Version Desktop (visible >= md) */}
      <aside className="glass m-3 mr-0 hidden md:flex w-56 lg:w-60 shrink-0 flex-col rounded-2xl p-4">
        {navContent(false)}
      </aside>

      {/* Version Mobile Drawer (< md) */}
      <AnimatePresence>
        {mobileOpen && (
          <div className="fixed inset-0 z-50 md:hidden">
            <motion.div
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.2 }}
              className="absolute inset-0 bg-black/60 backdrop-blur-sm"
              onClick={onCloseMobile}
            />
            <motion.aside
              initial={{ x: "-100%" }}
              animate={{ x: 0 }}
              exit={{ x: "-100%" }}
              transition={{ type: "spring", stiffness: 350, damping: 32 }}
              className="glass-strong relative z-10 flex h-full w-72 max-w-[85vw] flex-col p-5 shadow-2xl border-r border-ink/10"
              aria-label={t("nav.aria")}
            >
              {navContent(true)}
            </motion.aside>
          </div>
        )}
      </AnimatePresence>
    </>
  );
}
