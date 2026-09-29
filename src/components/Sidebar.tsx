import { motion } from "framer-motion";
import { Gamepad2, LayoutDashboard, PencilLine, Settings, Vault } from "lucide-react";
import { useApp, type Page } from "@/lib/store";
import { cn } from "@/lib/utils";

const ITEMS: { id: Page; label: string; icon: typeof Vault }[] = [
  { id: "dashboard", label: "Dashboard", icon: LayoutDashboard },
  { id: "games", label: "Mes Jeux", icon: Gamepad2 },
  { id: "editor", label: "Éditeur", icon: PencilLine },
  { id: "settings", label: "Paramètres", icon: Settings },
];

export function Sidebar() {
  const { page, setPage, games, scanning } = useApp();
  return (
    <aside className="glass m-3 mr-0 flex w-60 shrink-0 flex-col rounded-2xl p-4">
      <div className="mb-8 flex items-center gap-3 px-2 pt-1">
        <div className="grid h-10 w-10 place-items-center rounded-xl bg-gradient-to-br from-neon to-neon-cyan shadow-glow">
          <Vault size={20} className="text-white" />
        </div>
        <span className="font-display text-lg font-semibold tracking-tight">SaveVault</span>
      </div>

      <nav className="flex flex-col gap-1" aria-label="Navigation principale">
        {ITEMS.map(({ id, label, icon: Icon }) => {
          const active = page === id;
          return (
            <button
              key={id}
              onClick={() => setPage(id)}
              aria-current={active ? "page" : undefined}
              className={cn(
                "relative flex items-center gap-3 rounded-xl px-3 py-2.5 text-sm font-medium transition-colors",
                active ? "text-white" : "text-zinc-400 hover:text-zinc-100",
              )}
            >
              {active && (
                <motion.span
                  layoutId="nav-pill"
                  className="absolute inset-0 rounded-xl border border-neon/40 bg-neon/15"
                  transition={{ type: "spring", stiffness: 420, damping: 34 }}
                />
              )}
              <Icon size={18} className={cn("relative", active && "text-neon-soft")} />
              <span className="relative">{label}</span>
            </button>
          );
        })}
      </nav>

      <div className="mt-auto rounded-xl border border-white/10 bg-black/20 p-3 text-xs text-zinc-400">
        <div className="flex items-center gap-2">
          <span className={cn("h-2 w-2 rounded-full", scanning ? "animate-pulse bg-amber-400" : "bg-neon-cyan")} />
          {scanning ? "Analyse en cours…" : `${games.length} jeu${games.length > 1 ? "x" : ""} détecté${games.length > 1 ? "s" : ""}`}
        </div>
      </div>
    </aside>
  );
}
