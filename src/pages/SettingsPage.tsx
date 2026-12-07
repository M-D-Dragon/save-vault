import { useEffect, useMemo, useState } from "react";
import {
  Archive,
  BookOpen,
  Check,
  CheckCircle2,
  Copy,
  ExternalLink,
  FolderInput,
  FolderPlus,
  FolderX,
  HardDrive,
  Image,
  Monitor,
  Moon,
  Palette,
  PencilLine,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Sparkles,
  Sun,
  Trash2,
} from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { APP_VERSION, checkForAppUpdate, loadLastUpdateCheck, type UpdateCheckResult } from "@/lib/updater";
import { clearSteamCoverCache } from "@/lib/steam";
import { useApp, type DefaultEditorTab } from "@/lib/store";
import { formatBytes, formatDateTime, LANGUAGES, useI18n, type TKey } from "@/lib/i18n";
import { PALETTES, useTheme, type ThemeMode } from "@/lib/theme";
import { cn, errMsg } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { GlobalBackupDialog } from "@/components/GlobalBackupDialog";
import { GlobalImportDialog } from "@/components/GlobalImportDialog";
import { OnboardingDialog } from "@/components/OnboardingDialog";

const LIMITS = [5, 10, 20, 50, 0];

const MODES: { id: ThemeMode; label: TKey; icon: typeof Sun }[] = [
  { id: "system", label: "settings.mode.system", icon: Monitor },
  { id: "dark", label: "settings.mode.dark", icon: Moon },
  { id: "light", label: "settings.mode.light", icon: Sun },
];

const EDITOR_TABS: { id: DefaultEditorTab; label: TKey }[] = [
  { id: "auto", label: "settings.editorTab.auto" },
  { id: "quick", label: "settings.editorTab.quick" },
  { id: "fields", label: "settings.editorTab.fields" },
];

const chip = (active: boolean) =>
  cn(
    "rounded-xl border px-3.5 py-1.5 text-xs sm:text-sm font-medium transition-colors cursor-pointer",
    active ? "border-accent bg-accent/20 text-fg shadow-xs" : "border-ink/10 text-fg-soft hover:bg-ink/[0.06]",
  );

export default function SettingsPage() {
  const { games, scanning, rescan, settings, updateSettings, resetSettings } = useApp();
  const { t, lang, setLang } = useI18n();
  const { mode, setMode, accent, setAccent, resolved } = useTheme();
  const [dir, setDir] = useState("");
  const [backupsCount, setBackupsCount] = useState<number | null>(null);
  const [backupsSize, setBackupsSize] = useState<number>(0);
  const [portableMode, setPortableMode] = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);
  const [globalBackupOpen, setGlobalBackupOpen] = useState(false);
  const [globalImportOpen, setGlobalImportOpen] = useState(false);
  const [guideOpen, setGuideOpen] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateCheckResult | null>(null);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [lastCheckedAt, setLastCheckedAt] = useState<number | null>(() => loadLastUpdateCheck());
  const [appInfo, setAppInfo] = useState<api.AppRuntimeInfo>({
    version: APP_VERSION,
    installKind: "portable",
    portable: false,
  });

  const handleCheckUpdates = async (silent = false) => {
    setCheckingUpdate(true);
    setUpdateError(null);
    try {
      const res = await checkForAppUpdate();
      setUpdateInfo(res);
      if (res) {
        setLastCheckedAt(res.checkedAt);
        if (!silent) {
          if (res.hasUpdate) {
            toast.info(t("settings.updateAvailable", { version: res.latestVersion }));
          } else {
            toast.success(t("settings.upToDate", { version: res.currentVersion }));
          }
        }
      }
    } catch (e) {
      if (!silent) {
        setUpdateError(errMsg(e));
        toast.error(t("settings.updateError"), { description: errMsg(e) });
      }
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleInstallUpdate = async () => {
    if (!updateInfo?.downloadUrl || !updateInfo.assetName) return;
    setInstallingUpdate(true);
    setUpdateError(null);
    try {
      await api.installAppUpdate(updateInfo.downloadUrl, updateInfo.assetName, updateInfo.sha256);
    } catch (e) {
      setUpdateError(errMsg(e));
      toast.error(t("settings.updateError"), { description: errMsg(e) });
      setInstallingUpdate(false);
    }
  };

  useEffect(() => {
    api.getBackupsDir().then(setDir).catch(() => setDir(""));
    api.getAppInfo().then((info) => {
      setAppInfo(info);
      setPortableMode(info.portable);
    }).catch(() => {
      api.isPortableMode().then(setPortableMode).catch(() => setPortableMode(false));
    });
    api
      .listAllBackups()
      .then((list) => {
        setBackupsCount(list.length);
        setBackupsSize(list.reduce((n, b) => n + b.sizeBytes, 0));
      })
      .catch(() => setBackupsCount(null));
    if (settings.autoCheckUpdates !== false) {
      void handleCheckUpdates(true);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const activeGames = useMemo(() => games.filter((g) => !g.missing), [games]);
  const totalSavesSize = useMemo(() => activeGames.reduce((n, g) => n + g.sizeBytes, 0), [activeGames]);

  const openPath = async (target: string) => {
    if (!target) return;
    try {
      await api.openSaveFolder(target);
    } catch (e) {
      toast.error(t("card.openFolderFailed"), { description: errMsg(e) });
    }
  };

  const addCustomFolder = async () => {
    try {
      const p = await api.pickPath("folder");
      if (!p) return;
      if (settings.customPaths.includes(p)) {
        toast.info(t("games.alreadyTracked"));
        return;
      }
      updateSettings({ customPaths: [...settings.customPaths, p] });
      toast.success(t("settings.folderAdded"));
    } catch (e) {
      toast.error(t("games.addFailed"), { description: errMsg(e) });
    }
  };

  const handleClearCoverCache = () => {
    clearSteamCoverCache();
    toast.success(t("settings.coverCacheCleared"));
  };

  const handleResetAll = () => {
    if (!confirmReset) {
      setConfirmReset(true);
      setTimeout(() => setConfirmReset(false), 3500);
      return;
    }
    resetSettings();
    setConfirmReset(false);
    toast.success(t("settings.resetDone"));
  };

  return (
    <div className="h-full overflow-y-auto pr-2 pb-8">
      <div className="mx-auto max-w-5xl space-y-5">
        <header className="flex flex-wrap items-center justify-between gap-4">
          <div>
            <h1 className="font-display text-2xl font-bold tracking-tight">{t("settings.title")}</h1>
            <p className="text-sm text-fg-muted">{t("settings.subtitle")}</p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="glass" size="sm" onClick={() => void rescan()} disabled={scanning}>
              <RefreshCw size={14} className={scanning ? "animate-spin" : "text-accent-soft"} />
              {t("games.rescan")}
            </Button>
            {dir && (
              <Button variant="glass" size="sm" onClick={() => void openPath(dir)}>
                <ExternalLink size={14} className="text-accent-soft" />
                {t("settings.openVault")}
              </Button>
            )}
          </div>
        </header>

        {/* Bento Settings Grid */}
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-5">
          {/* 1. Apparence & Langue */}
          <section className="glass rounded-2xl p-5 sm:p-6 space-y-5">
            <div className="flex items-center gap-2.5">
              <div className="grid h-9 w-9 place-items-center rounded-xl bg-accent/15 text-accent-soft border border-accent/20">
                <Palette size={17} />
              </div>
              <div>
                <h2 className="font-display text-base font-semibold">{t("settings.appearance")}</h2>
                <p className="text-xs text-fg-muted">{t("settings.appearanceDesc")}</p>
              </div>
            </div>

            <div>
              <p className="mb-2 text-xs font-semibold uppercase tracking-wider text-fg-faint">{t("settings.language")}</p>
              <div className="flex flex-wrap gap-2">
                {LANGUAGES.map((l) => (
                  <button key={l.id} onClick={() => setLang(l.id)} aria-pressed={lang === l.id} className={cn(chip(lang === l.id), "flex items-center gap-2")}>
                    <span
                      aria-hidden
                      className="rounded bg-ink/10 px-1.5 py-0.5 text-[10px] font-bold tracking-wider uppercase text-accent-soft"
                    >
                      {l.flag}
                    </span>
                    {l.label}
                  </button>
                ))}
              </div>
            </div>

            <div>
              <p className="mb-2 text-xs font-semibold uppercase tracking-wider text-fg-faint">{t("settings.mode")}</p>
              <div className="flex flex-wrap gap-2">
                {MODES.map(({ id, label, icon: Icon }) => (
                  <button key={id} onClick={() => setMode(id)} aria-pressed={mode === id} className={cn(chip(mode === id), "flex items-center gap-2")}>
                    <Icon size={14} /> {t(label)}
                  </button>
                ))}
              </div>
            </div>

            <div>
              <p className="mb-2 text-xs font-semibold uppercase tracking-wider text-fg-faint">{t("settings.accent")}</p>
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
                        "grid h-10 w-10 place-items-center rounded-full border-2 transition-transform hover:scale-110 cursor-pointer",
                        active ? "border-fg shadow-glow" : "border-transparent",
                      )}
                      style={{ background: `linear-gradient(135deg, rgb(${tones.accent}), rgb(${tones.accent2}))` }}
                    >
                      {active && <Check size={16} className="text-white drop-shadow" />}
                    </button>
                  );
                })}
              </div>
            </div>
          </section>

          {/* 2. Sécurité & Coffre de Backups */}
          <section className="glass rounded-2xl p-5 sm:p-6 space-y-5">
            <div className="flex items-center gap-2.5">
              <div className="grid h-9 w-9 place-items-center rounded-xl bg-accent/15 text-accent-soft border border-accent/20">
                <ShieldCheck size={17} />
              </div>
              <div>
                <h2 className="font-display text-base font-semibold">{t("settings.securityTitle")}</h2>
                <p className="text-xs text-fg-muted">{t("settings.securityDesc")}</p>
              </div>
            </div>

            <div className="flex items-center justify-between gap-4 rounded-xl border border-ink/10 bg-well/60 p-3.5">
              <div>
                <p className="text-sm font-medium">{t("settings.backupBefore")}</p>
                <p className="text-xs text-fg-muted mt-0.5">{t("settings.backupBeforeDesc")}</p>
              </div>
              <Switch checked={settings.backupBeforeEdit} onCheckedChange={(v) => updateSettings({ backupBeforeEdit: v })} aria-label={t("settings.backupBeforeAria")} />
            </div>

            <div>
              <p className="text-sm font-medium">{t("settings.keep")}</p>
              <p className="mb-2.5 text-xs text-fg-muted">{t("settings.keepDesc")}</p>
              <div className="flex flex-wrap gap-2">
                {LIMITS.map((n) => (
                  <button key={n} onClick={() => updateSettings({ maxBackups: n })} className={chip(settings.maxBackups === n)}>
                    {n === 0 ? t("settings.unlimited") : n}
                  </button>
                ))}
              </div>
            </div>

            <div>
              <p className="mb-1.5 text-xs font-semibold uppercase tracking-wider text-fg-faint">{t("settings.location")}</p>
              <div className="flex items-center gap-2 rounded-xl border border-ink/10 bg-well px-3 py-2 text-xs">
                <span className="min-w-0 flex-1 truncate font-mono text-fg-soft select-all" title={dir}>{dir || "—"}</span>
                {dir && (
                  <>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7 shrink-0"
                      onClick={() => {
                        navigator.clipboard.writeText(dir);
                        toast.success(t("card.pathCopied"));
                      }}
                      title={t("card.copyPath")}
                      aria-label={t("card.copyPath")}
                    >
                      <Copy size={13} />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon"
                      className="h-7 w-7 shrink-0 text-accent-soft"
                      onClick={() => void openPath(dir)}
                      title={t("settings.openVault")}
                      aria-label={t("settings.openVault")}
                    >
                      <ExternalLink size={13} />
                    </Button>
                  </>
                )}
              </div>
            </div>

            <div className="flex flex-wrap gap-2 pt-1">
              <Button variant="glass" size="sm" onClick={() => setGlobalBackupOpen(true)} disabled={games.length === 0}>
                <Archive size={14} className="text-accent-soft" />
                {t("globalBackup.btn")}
              </Button>
              <Button variant="glass" size="sm" onClick={() => setGlobalImportOpen(true)}>
                <FolderInput size={14} />
                {t("globalImport.btn")}
              </Button>
            </div>

            <div className="border-t border-ink/10 pt-4 space-y-2">
              <div className="flex items-center justify-between gap-2">
                <div>
                  <p className="text-sm font-medium">{t("settings.cloudMirrorTitle")}</p>
                  <p className="text-xs text-fg-muted">{t("settings.cloudMirrorDesc")}</p>
                </div>
                <div className="flex items-center gap-1.5">
                  <Button
                    variant="glass"
                    size="sm"
                    onClick={async () => {
                      const p = await api.pickPath("folder");
                      if (p) updateSettings({ cloudMirrorDir: p });
                    }}
                  >
                    <FolderPlus size={14} className="text-accent-soft" />
                    {t("smartImport.browse")}
                  </Button>
                  {settings.cloudMirrorDir && (
                    <Button variant="ghost" size="icon" className="h-8 w-8 hover:text-rose-500" onClick={() => updateSettings({ cloudMirrorDir: "" })} aria-label={t("common.delete")}>
                      <Trash2 size={14} />
                    </Button>
                  )}
                </div>
              </div>
              {settings.cloudMirrorDir && (
                <p className="truncate rounded-xl border border-ink/10 bg-well px-3 py-1.5 font-mono text-xs text-fg-soft" title={settings.cloudMirrorDir}>
                  {settings.cloudMirrorDir}
                </p>
              )}
            </div>
          </section>

          {/* 3. Détection des jeux & Jaquettes */}
          <section className="glass rounded-2xl p-5 sm:p-6 space-y-5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2.5">
                <div className="grid h-9 w-9 place-items-center rounded-xl bg-accent/15 text-accent-soft border border-accent/20">
                  <Image size={17} />
                </div>
                <div>
                  <h2 className="font-display text-base font-semibold">{t("settings.detectionTitle")}</h2>
                  <p className="text-xs text-fg-muted">{t("settings.detectionDesc")}</p>
                </div>
              </div>
              <Button variant="glass" size="sm" onClick={addCustomFolder}>
                <FolderPlus size={14} className="text-accent-soft" />
                {t("games.addFolder")}
              </Button>
            </div>

            <div className="flex items-center justify-between gap-4 rounded-xl border border-ink/10 bg-well/60 p-3.5">
              <div>
                <p className="text-sm font-medium">{t("settings.steamCovers")}</p>
                <p className="text-xs text-fg-muted mt-0.5">{t("settings.steamCoversDesc")}</p>
              </div>
              <Switch
                checked={settings.steamCoversEnabled}
                onCheckedChange={(v) => updateSettings({ steamCoversEnabled: v })}
                aria-label={t("settings.steamCovers")}
              />
            </div>

            <div className="flex items-center justify-between gap-3">
              <span className="text-xs text-fg-muted">{t("settings.coverCacheHint")}</span>
              <Button variant="glass" size="sm" onClick={handleClearCoverCache}>
                <Trash2 size={13} />
                {t("settings.clearCoverCache")}
              </Button>
            </div>

            <div>
              <p className="mb-2 text-xs font-semibold uppercase tracking-wider text-fg-faint">{t("settings.customFolders")}</p>
              {settings.customPaths.length === 0 ? (
                <p className="rounded-xl border border-dashed border-ink/10 bg-well/40 px-3 py-3 text-xs text-fg-muted">{t("settings.customNone")}</p>
              ) : (
                <ul className="space-y-2 max-h-44 overflow-y-auto pr-1">
                  {settings.customPaths.map((p) => (
                    <li key={p} className="flex items-center gap-2 rounded-xl border border-ink/10 bg-well px-3 py-2 text-xs">
                      <span className="min-w-0 flex-1 truncate font-mono text-fg-soft" title={p}>{p}</span>
                      <Button variant="ghost" size="icon" className="h-7 w-7 shrink-0" aria-label={t("card.openFolder")} title={t("card.openFolder")} onClick={() => void openPath(p)}>
                        <ExternalLink size={13} />
                      </Button>
                      <Button variant="ghost" size="icon" className="h-7 w-7 shrink-0 hover:text-rose-500" aria-label={t("settings.unfollow")} title={t("settings.unfollow")} onClick={() => updateSettings({ customPaths: settings.customPaths.filter((x) => x !== p) })}>
                        <FolderX size={14} />
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </section>

          {/* 4. Éditeur & Diagnostics du coffre */}
          <section className="glass rounded-2xl p-5 sm:p-6 flex flex-col justify-between space-y-5">
            <div className="space-y-5">
              <div className="flex items-center gap-2.5">
                <div className="grid h-9 w-9 place-items-center rounded-xl bg-accent/15 text-accent-soft border border-accent/20">
                  <PencilLine size={17} />
                </div>
                <div>
                  <h2 className="font-display text-base font-semibold">{t("settings.editorTitle")}</h2>
                  <p className="text-xs text-fg-muted">{t("settings.editorDesc")}</p>
                </div>
              </div>

              <div>
                <p className="mb-2 text-xs font-semibold uppercase tracking-wider text-fg-faint">{t("settings.editorTabLabel")}</p>
                <div className="flex flex-wrap gap-2">
                  {EDITOR_TABS.map((et) => (
                    <button
                      key={et.id}
                      onClick={() => updateSettings({ defaultEditorTab: et.id })}
                      aria-pressed={settings.defaultEditorTab === et.id}
                      className={chip(settings.defaultEditorTab === et.id)}
                    >
                      {t(et.label)}
                    </button>
                  ))}
                </div>
              </div>

              <div className="rounded-xl border border-ink/10 bg-well/60 p-3.5 space-y-2">
                <div className="flex items-center gap-2 text-xs font-semibold text-fg-soft">
                  <HardDrive size={14} className="text-accent-soft" />
                  <span>{t("settings.vaultStatsTitle")}</span>
                </div>
                <div className="grid grid-cols-3 gap-2 text-xs">
                  <div>
                    <span className="text-[11px] text-fg-faint block">{t("dash.statGames")}</span>
                    <span className="font-display text-base font-bold tabular-nums">{activeGames.length}</span>
                  </div>
                  <div>
                    <span className="text-[11px] text-fg-faint block">{t("dash.statSize")}</span>
                    <span className="font-display text-base font-bold tabular-nums">{formatBytes(totalSavesSize)}</span>
                  </div>
                  <div>
                    <span className="text-[11px] text-fg-faint block">{t("backupsPage.statTotalBackups")}</span>
                    <span className="font-display text-base font-bold tabular-nums">
                      {backupsCount !== null ? `${backupsCount} (${formatBytes(backupsSize)})` : "—"}
                    </span>
                  </div>
                </div>
              </div>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3 border-t border-ink/10 pt-4">
              <div className="flex flex-wrap items-center gap-2 text-xs text-fg-faint">
                <span>SaveVault v{appInfo.version} · Ctrl+S</span>
                {portableMode && (
                  <span className="rounded-full border border-accent/35 bg-accent/15 px-2 py-0.5 text-[11px] font-medium text-accent-soft">
                    {t("settings.portableActive")}
                  </span>
                )}
              </div>
              <Button variant={confirmReset ? "danger" : "glass"} size="sm" onClick={handleResetAll}>
                <RotateCcw size={13} />
                {confirmReset ? t("settings.resetConfirm") : t("settings.resetBtn")}
              </Button>
            </div>
          </section>

          {/* 5. Media Vault — Contenu des albums (Jeux uniquement vs PC complet / Xbox Game Bar) */}
          <section className="glass rounded-2xl p-5 sm:p-6 space-y-5 lg:col-span-2">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <div className="grid h-9 w-9 place-items-center rounded-xl bg-accent/15 text-accent-soft border border-accent/20">
                  <Image size={17} />
                </div>
                <div>
                  <h2 className="font-display text-base font-semibold">{t("settings.mediaTitle")}</h2>
                  <p className="text-xs text-fg-muted">{t("settings.mediaDesc")}</p>
                </div>
              </div>
              <Button
                variant="glass"
                size="sm"
                onClick={async () => {
                  const p = await api.pickPath("folder");
                  if (!p) return;
                  const cur = settings.mediaDirs ?? [];
                  if (cur.includes(p)) {
                    toast.info(t("media.folderAlreadyAdded"));
                    return;
                  }
                  updateSettings({ mediaDirs: [...cur, p] });
                  toast.success(t("media.folderAdded"));
                }}
              >
                <FolderPlus size={14} className="text-accent-soft" />
                {t("media.addFolder")}
              </Button>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {(
                [
                  {
                    id: "gamesOnly" as const,
                    title: t("settings.mediaScopeGamesTitle"),
                    desc: t("settings.mediaScopeGamesDesc"),
                  },
                  {
                    id: "allMedia" as const,
                    title: t("settings.mediaScopeAllTitle"),
                    desc: t("settings.mediaScopeAllDesc"),
                  },
                ]
              ).map((opt) => {
                const active = (settings.mediaScope ?? "gamesOnly") === opt.id;
                return (
                  <button
                    key={opt.id}
                    type="button"
                    onClick={() => updateSettings({ mediaScope: opt.id })}
                    aria-pressed={active}
                    className={cn(
                      "rounded-2xl border p-4 text-left transition-all cursor-pointer",
                      active
                        ? "border-accent/55 bg-accent/15 shadow-xs"
                        : "border-ink/10 bg-well/60 hover:border-ink/25 hover:bg-well",
                    )}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-sm font-semibold text-fg">{opt.title}</span>
                      {active && (
                        <span className="grid h-5 w-5 place-items-center rounded-full bg-accent text-white">
                          <Check size={12} />
                        </span>
                      )}
                    </div>
                    <p className="mt-1 text-xs text-fg-muted leading-relaxed">{opt.desc}</p>
                  </button>
                );
              })}
            </div>

            <div>
              <p className="mb-2 text-xs font-semibold uppercase tracking-wider text-fg-faint">
                {t("media.customFolders")}
              </p>
              {(settings.mediaDirs ?? []).length === 0 ? (
                <p className="rounded-xl border border-dashed border-ink/10 bg-well/40 px-3 py-3 text-xs text-fg-muted">
                  {t("settings.mediaCustomNone")}
                </p>
              ) : (
                <ul className="space-y-2 max-h-40 overflow-y-auto pr-1">
                  {(settings.mediaDirs ?? []).map((p) => (
                    <li key={p} className="flex items-center gap-2 rounded-xl border border-ink/10 bg-well px-3 py-2 text-xs">
                      <span className="min-w-0 flex-1 truncate font-mono text-fg-soft" title={p}>
                        {p}
                      </span>
                      <Button
                        variant="ghost"
                        size="icon"
                        className="h-7 w-7 shrink-0"
                        aria-label={t("card.openFolder")}
                        title={t("card.openFolder")}
                        onClick={() => void openPath(p)}
                      >
                        <ExternalLink size={13} />
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon"
                        className="h-7 w-7 shrink-0 hover:text-rose-500"
                        aria-label={t("settings.unfollow")}
                        title={t("settings.unfollow")}
                        onClick={() =>
                          updateSettings({ mediaDirs: (settings.mediaDirs ?? []).filter((x) => x !== p) })
                        }
                      >
                        <FolderX size={14} />
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </section>

          {/* 6. Stabilité LTS (v0.1.0), Audit Sécurité & Centre d'aide */}
          <section className="glass rounded-2xl p-5 sm:p-6 space-y-4 lg:col-span-2">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <div className="grid h-9 w-9 place-items-center rounded-xl bg-emerald-500/15 text-emerald-400 border border-emerald-400/25">
                  <ShieldCheck size={17} />
                </div>
                <div>
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="font-display text-base font-semibold">{t("settings.ltsTitle")}</h2>
                    <span className="rounded-full border border-emerald-400/30 bg-emerald-500/10 px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wider text-emerald-400">
                      {t("settings.ltsBadge", { version: appInfo.version })}
                    </span>
                  </div>
                  <p className="text-xs text-fg-muted">{t("settings.ltsDesc", { version: appInfo.version })}</p>
                </div>
              </div>
              <Button variant="primary" size="sm" onClick={() => setGuideOpen(true)}>
                <BookOpen size={14} />
                {t("settings.openGuideBtn")}
              </Button>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
              {(
                [
                  "settings.auditAtomic",
                  "settings.auditDeleteGuard",
                  "settings.auditZipSlip",
                  "settings.auditAutoBackup",
                  "settings.auditZeroTelemetry",
                ] as const
              ).map((k) => (
                <div key={k} className="flex items-center gap-2 rounded-xl border border-ink/10 bg-well/60 px-3 py-2 text-xs text-fg-soft">
                  <CheckCircle2 size={14} className="shrink-0 text-emerald-400" />
                  <span>{t(k)}</span>
                </div>
              ))}
            </div>

            {/* Mises à jour automatiques (modèle craft-launcher) */}
            <div className="border-t border-ink/10 pt-4 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-2.5">
                  <div className="grid h-8 w-8 place-items-center rounded-xl bg-accent/15 text-accent-soft border border-accent/20">
                    <Sparkles size={15} />
                  </div>
                  <div>
                    <h3 className="text-sm font-semibold text-fg">{t("settings.updatesTitle")}</h3>
                    <p className="text-xs text-fg-muted">{t("settings.updatesDesc")}</p>
                  </div>
                </div>
                <Button
                  variant="glass"
                  size="sm"
                  onClick={() => void handleCheckUpdates(false)}
                  disabled={checkingUpdate || installingUpdate}
                >
                  <RefreshCw size={13} className={checkingUpdate ? "animate-spin text-accent-soft" : "text-accent-soft"} />
                  {checkingUpdate ? t("settings.checkingUpdates") : t("settings.checkUpdatesBtn")}
                </Button>
              </div>

              <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
                {/* Carte statut + auto-installation */}
                <div className="flex flex-col justify-between gap-3 rounded-xl border border-ink/10 bg-well/60 p-3.5">
                  <div className="flex items-center justify-between gap-3">
                    <div>
                      <p className="text-xs font-semibold text-fg">
                        SaveVault v{appInfo.version}
                        <span className="ml-2 rounded bg-ink/10 px-1.5 py-0.5 text-[10px] uppercase text-fg-muted">
                          {appInfo.installKind}
                        </span>
                      </p>
                      <p className="text-[11px] text-fg-muted mt-0.5">
                        {checkingUpdate
                          ? t("settings.checkingUpdates")
                          : updateInfo?.hasUpdate
                          ? t("settings.updateAvailable", { version: updateInfo.latestVersion })
                          : lastCheckedAt
                          ? `${t("settings.upToDate", { version: appInfo.version })} · ${t("settings.checkedAt", { time: formatDateTime(lastCheckedAt) })}`
                          : t("settings.notCheckedYet")}
                      </p>
                    </div>
                  </div>

                  <div className="flex items-center justify-between gap-3 border-t border-ink/10 pt-2.5">
                    <span className="text-xs font-medium text-fg">{t("settings.autoUpdate")}</span>
                    <Switch
                      checked={settings.autoCheckUpdates !== false}
                      onCheckedChange={(v) => updateSettings({ autoCheckUpdates: v })}
                      aria-label={t("settings.autoUpdate")}
                    />
                  </div>

                  {updateInfo?.hasUpdate && (
                    <div className="rounded-xl border border-accent/35 bg-accent/10 p-3 space-y-2.5">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="text-xs font-semibold text-accent-soft">
                          {updateInfo.releaseName}
                        </span>
                        {updateInfo.sha256 && (
                          <span className="rounded-md border border-emerald-500/30 bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-400">
                            {t("settings.shaVerified")}
                          </span>
                        )}
                      </div>
                      {updateInfo.notes && (
                        <p className="max-h-24 overflow-y-auto whitespace-pre-wrap text-[11px] leading-relaxed text-fg-muted">
                          {updateInfo.notes}
                        </p>
                      )}
                      <div className="flex flex-wrap items-center gap-2">
                        {updateInfo.downloadUrl && updateInfo.assetName && (
                          <Button
                            variant="primary"
                            size="sm"
                            disabled={installingUpdate}
                            onClick={() => void handleInstallUpdate()}
                          >
                            <Sparkles size={13} className={installingUpdate ? "animate-spin" : ""} />
                            {installingUpdate
                              ? t("settings.installingUpdate")
                              : `${t("settings.installUpdateBtn")} (v${updateInfo.latestVersion})`}
                          </Button>
                        )}
                        <a
                          href={updateInfo.releaseUrl}
                          target="_blank"
                          rel="noreferrer"
                          className="inline-flex items-center gap-1 rounded-lg border border-ink/15 px-2.5 py-1.5 text-xs font-medium text-fg-soft hover:bg-ink/[0.06]"
                        >
                          <ExternalLink size={12} />
                          {t("settings.fullNotesBtn")}
                        </a>
                      </div>
                    </div>
                  )}

                  {updateError && (
                    <p className="text-[11px] text-rose-400">{updateError}</p>
                  )}
                </div>

                {/* Carte "Nouveautés de cette version" (seulement si la release courante existe sur GitHub, comme craft-launcher) */}
                {updateInfo?.runningRelease ? (
                  <div className="flex flex-col justify-between gap-2.5 rounded-xl border border-ink/10 bg-well/60 p-3.5">
                    <div className="space-y-1.5">
                      <div className="flex items-center justify-between gap-2">
                        <h4 className="text-xs font-semibold text-fg">
                          {t("settings.whatsNewTitle", { version: updateInfo.runningRelease.version })}
                        </h4>
                        <span className="text-[11px] text-fg-faint">
                          {formatDateTime(Math.floor(new Date(updateInfo.runningRelease.publishedAt).getTime() / 1000))}
                        </span>
                      </div>
                      {updateInfo.runningRelease.notes && (
                        <div className="max-h-36 overflow-y-auto whitespace-pre-wrap rounded-lg border border-ink/10 bg-surface/50 p-2.5 text-[11px] leading-relaxed text-fg-muted">
                          {updateInfo.runningRelease.notes}
                        </div>
                      )}
                    </div>
                    <a
                      href={updateInfo.runningRelease.htmlUrl}
                      target="_blank"
                      rel="noreferrer"
                      className="inline-flex items-center justify-center gap-1.5 rounded-lg border border-ink/10 bg-surface/60 px-3 py-1.5 text-xs font-medium text-fg-soft hover:border-accent/40 hover:text-fg"
                    >
                      <ExternalLink size={12} />
                      {t("settings.fullNotesBtn")}
                    </a>
                  </div>
                ) : (
                  <div className="flex items-center justify-between rounded-xl border border-dashed border-ink/10 bg-well/30 px-4 py-3 text-xs text-fg-muted">
                    <span>{t("settings.updatesDesc")}</span>
                  </div>
                )}
              </div>
            </div>
          </section>
        </div>
      </div>

      <GlobalBackupDialog open={globalBackupOpen} onClose={() => setGlobalBackupOpen(false)} games={games} />
      <GlobalImportDialog open={globalImportOpen} onClose={() => setGlobalImportOpen(false)} />
      <OnboardingDialog open={guideOpen} onClose={() => setGuideOpen(false)} />
    </div>
  );
}
