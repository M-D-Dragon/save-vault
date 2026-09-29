import { useEffect, useState } from "react";
import { Check, FolderX, Monitor, Moon, Sun } from "lucide-react";
import * as api from "@/lib/api";
import { useApp } from "@/lib/store";
import { LANGUAGES, useI18n, type TKey } from "@/lib/i18n";
import { PALETTES, useTheme, type ThemeMode } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";

const LIMITS = [5, 10, 20, 50, 0];

const MODES: { id: ThemeMode; label: TKey; icon: typeof Sun }[] = [
  { id: "system", label: "settings.mode.system", icon: Monitor },
  { id: "dark", label: "settings.mode.dark", icon: Moon },
  { id: "light", label: "settings.mode.light", icon: Sun },
];

const chip = (active: boolean) =>
  cn(
    "rounded-lg border px-4 py-1.5 text-sm transition-colors",
    active ? "border-accent bg-accent/20 text-fg" : "border-ink/10 text-fg-soft hover:bg-ink/[0.06]",
  );

export default function SettingsPage() {
  const { settings, updateSettings } = useApp();
  const { t, lang, setLang } = useI18n();
  const { mode, setMode, accent, setAccent, resolved } = useTheme();
  const [dir, setDir] = useState("");
  useEffect(() => { api.getBackupsDir().then(setDir).catch(() => setDir("")); }, []);

  return (
    <div className="h-full max-w-2xl overflow-y-auto pr-2">
      <h1 className="font-display text-2xl font-semibold">{t("settings.title")}</h1>
      <p className="mb-6 text-sm text-fg-muted">{t("settings.subtitle")}</p>

      <div className="glass mb-5 space-y-6 rounded-2xl p-6">
        <div>
          <p className="font-display text-base font-semibold">{t("settings.appearance")}</p>
          <p className="text-sm text-fg-muted">{t("settings.appearanceDesc")}</p>
        </div>

        <div>
          <p className="mb-2 font-medium">{t("settings.language")}</p>
          <div className="flex flex-wrap gap-2">
            {LANGUAGES.map((l) => (
              <button key={l.id} onClick={() => setLang(l.id)} aria-pressed={lang === l.id} className={cn(chip(lang === l.id), "flex items-center gap-2")}>
                <span aria-hidden>{l.flag}</span> {l.label}
              </button>
            ))}
          </div>
        </div>

        <div>
          <p className="mb-2 font-medium">{t("settings.mode")}</p>
          <div className="flex flex-wrap gap-2">
            {MODES.map(({ id, label, icon: Icon }) => (
              <button key={id} onClick={() => setMode(id)} aria-pressed={mode === id} className={cn(chip(mode === id), "flex items-center gap-2")}>
                <Icon size={15} /> {t(label)}
              </button>
            ))}
          </div>
        </div>

        <div>
          <p className="mb-2 font-medium">{t("settings.accent")}</p>
          <div className="flex flex-wrap gap-3">
            {PALETTES.map((p) => {
              const tones = p[resolved];
              const active = accent === p.id;
              const name = t(`settings.accent.${p.id}` as TKey);
              return (
                <button
                  key={p.id}
                  onClick={() => setAccent(p.id)}
                  aria-pressed={active}
                  aria-label={name}
                  title={name}
                  className={cn(
                    "grid h-10 w-10 place-items-center rounded-full border-2 transition-transform hover:scale-110",
                    active ? "border-fg" : "border-transparent",
                  )}
                  style={{ background: `linear-gradient(135deg, rgb(${tones.accent}), rgb(${tones.accent2}))` }}
                >
                  {active && <Check size={16} className="text-white drop-shadow" />}
                </button>
              );
            })}
          </div>
        </div>
      </div>

      <div className="glass space-y-6 rounded-2xl p-6">
        <div className="flex items-center justify-between gap-6">
          <div>
            <p className="font-medium">{t("settings.backupBefore")}</p>
            <p className="text-sm text-fg-muted">{t("settings.backupBeforeDesc")}</p>
          </div>
          <Switch checked={settings.backupBeforeEdit} onCheckedChange={(v) => updateSettings({ backupBeforeEdit: v })} aria-label={t("settings.backupBeforeAria")} />
        </div>

        <div>
          <p className="font-medium">{t("settings.keep")}</p>
          <p className="mb-3 text-sm text-fg-muted">{t("settings.keepDesc")}</p>
          <div className="flex gap-2">
            {LIMITS.map((n) => (
              <button key={n} onClick={() => updateSettings({ maxBackups: n })} className={chip(settings.maxBackups === n)}>
                {n === 0 ? t("settings.unlimited") : n}
              </button>
            ))}
          </div>
        </div>

        <div>
          <p className="font-medium">{t("settings.customFolders")}</p>
          {settings.customPaths.length === 0 ? (
            <p className="mt-1 text-sm text-fg-muted">{t("settings.customNone")}</p>
          ) : (
            <ul className="mt-2 space-y-2">
              {settings.customPaths.map((p) => (
                <li key={p} className="flex items-center gap-2 rounded-lg border border-ink/10 bg-well px-3 py-2 text-xs">
                  <span className="min-w-0 flex-1 break-all text-fg-soft">{p}</span>
                  <Button variant="ghost" size="icon" aria-label={t("settings.unfollow")} onClick={() => updateSettings({ customPaths: settings.customPaths.filter((x) => x !== p) })}>
                    <FolderX size={15} />
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </div>

        <div>
          <p className="font-medium">{t("settings.location")}</p>
          <p className="mt-1 break-all rounded-lg border border-ink/10 bg-well px-3 py-2 text-xs text-fg-soft">{dir || "—"}</p>
        </div>
      </div>
    </div>
  );
}
