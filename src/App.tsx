import { lazy, Suspense } from "react";
import { AnimatePresence, MotionConfig, motion } from "framer-motion";
import { Toaster } from "sonner";
import { AppProvider, useApp } from "@/lib/store";
import { I18nProvider } from "@/lib/i18n";
import { ThemeProvider, useTheme } from "@/lib/theme";
import { Sidebar } from "@/components/Sidebar";

const Dashboard = lazy(() => import("@/pages/Dashboard"));
const Games = lazy(() => import("@/pages/Games"));
const Backups = lazy(() => import("@/pages/Backups"));
const Editor = lazy(() => import("@/pages/Editor"));
const SettingsPage = lazy(() => import("@/pages/SettingsPage"));

function Shell() {
  const { page } = useApp();
  const View = { dashboard: Dashboard, games: Games, backups: Backups, editor: Editor, settings: SettingsPage }[page];
  return (
    <div className="flex h-full">
      <Sidebar />
      <main className="min-w-0 flex-1 overflow-hidden p-8 pr-6">
        <AnimatePresence mode="wait">
          <motion.div
            key={page}
            className="h-full"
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
