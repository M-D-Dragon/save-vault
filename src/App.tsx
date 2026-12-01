import { lazy, Suspense, useEffect, useState } from "react";
import { AnimatePresence, MotionConfig, motion } from "framer-motion";
import { Menu, Vault, X } from "lucide-react";
import { Toaster, toast } from "sonner";
import { AppProvider, useApp } from "@/lib/store";
import { checkForAppUpdate } from "@/lib/updater";
import { I18nProvider, useI18n, type TKey } from "@/lib/i18n";
import { ThemeProvider, useTheme } from "@/lib/theme";
import { Sidebar } from "@/components/Sidebar";
import { CommandPalette } from "@/components/CommandPalette";
import { OnboardingDialog } from "@/components/OnboardingDialog";

const Dashboard = lazy(() => import("@/pages/Dashboard"));
const Games = lazy(() => import("@/pages/Games"));
const MediaVault = lazy(() => import("@/pages/MediaVault"));
const Backups = lazy(() => import("@/pages/Backups"));
const Editor = lazy(() => import("@/pages/Editor"));
const SettingsPage = lazy(() => import("@/pages/SettingsPage"));

const ONBOARDING_KEY = "savevault.onboarding_seen";

function Shell() {
  const { page, settings, setPage } = useApp();
  const { t } = useI18n();
  const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [onboardingOpen, setOnboardingOpen] = useState(() => {
    try {
      return !localStorage.getItem(ONBOARDING_KEY);
    } catch {
      return false;
    }
  });

  useEffect(() => {
    if (!settings.autoCheckUpdates) return;
    let alive = true;
    const timer = setTimeout(() => {
      checkForAppUpdate(settings.updateChannel ?? "stable")
        .then((res) => {
          if (!alive || !res?.hasUpdate) return;
          toast.info(t("settings.updateAvailable", { version: `v${res.latestVersion}` }), {
            description: res.releaseName,
            action: {
              label: t("settings.downloadUpdate"),
              onClick: () => setPage("settings"),
            },
          });
        })
        .catch(() => {});
    }, 3500);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [settings.autoCheckUpdates, settings.updateChannel, setPage, t]);

  const closeOnboarding = () => {
    setOnboardingOpen(false);
    try {
      localStorage.setItem(ONBOARDING_KEY, "1");
    } catch {}
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const View = {
    dashboard: Dashboard,
    games: Games,
    media: MediaVault,
    backups: Backups,
    editor: Editor,
    settings: SettingsPage,
  }[page];

  const pageTitleKey = `nav.${page}` as TKey;

  return (
    <div className="relative flex h-full flex-col md:flex-row overflow-hidden spatial-grid">
      <CommandPalette open={paletteOpen} onOpenChange={setPaletteOpen} />
      <OnboardingDialog open={onboardingOpen} onClose={closeOnboarding} />
      {/* Ambient spatial depth orbs (GPU-static, theme-linked) */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute -top-32 left-1/4 h-96 w-96 rounded-full bg-accent/10 blur-3xl"
      />
      <div
        aria-hidden="true"
        className="pointer-events-none absolute -bottom-36 right-1/5 h-96 w-96 rounded-full bg-accent-2/10 blur-3xl"
      />

      {/* Mobile Top Header (visible only on < md) */}
      <header className="flex md:hidden items-center justify-between border-b border-ink/10 bg-well/80 backdrop-blur-md px-4 py-2.5 shrink-0 z-20">
        <div className="flex items-center gap-2.5">
          <div className="grid h-8 w-8 place-items-center rounded-lg bg-gradient-to-br from-accent to-accent-2 shadow-glow">
            <Vault size={16} className="text-white" />
          </div>
          <span className="font-display text-sm font-semibold tracking-tight">SaveVault</span>
          <span className="text-fg-faint">/</span>
          <span className="text-xs font-medium text-fg-muted">{t(pageTitleKey)}</span>
        </div>
        <button
          onClick={() => setMobileMenuOpen((o) => !o)}
          className="rounded-lg p-2 text-fg-muted hover:bg-ink/10 hover:text-fg transition-colors"
          aria-label="Menu"
        >
          {mobileMenuOpen ? <X size={18} /> : <Menu size={18} />}
        </button>
      </header>

      {/* Sidebar: desktop persistent (>= md) & mobile drawer (< md) */}
      <Sidebar
        mobileOpen={mobileMenuOpen}
        onCloseMobile={() => setMobileMenuOpen(false)}
        onOpenPalette={() => setPaletteOpen(true)}
      />

      {/* Main content view */}
      <main className="relative z-10 min-w-0 flex-1 overflow-hidden p-3.5 sm:p-5 md:p-6 lg:p-8 flex flex-col">
        <AnimatePresence mode="wait">
          <motion.div
            key={page}
            className="h-full flex-1 overflow-hidden"
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.16 }}
          >
            <Suspense fallback={<div className="flex h-full items-center justify-center text-sm text-fg-muted">Chargement…</div>}>
              <View />
            </Suspense>
          </motion.div>
        </AnimatePresence>
      </main>
    </div>
  );
}

function ThemedToaster() {
  const { resolved } = useTheme();
  return <Toaster position="bottom-right" theme={resolved} />;
}

export default function App() {
  return (
    <MotionConfig reducedMotion="user">
      <ThemeProvider>
        <I18nProvider>
          <AppProvider>
            <Shell />
            <ThemedToaster />
          </AppProvider>
        </I18nProvider>
      </ThemeProvider>
    </MotionConfig>
  );
}
