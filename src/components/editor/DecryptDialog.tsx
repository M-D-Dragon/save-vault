import { useCallback, useEffect, useState } from "react";
import {
  BookmarkPlus,
  CheckCircle2,
  Cpu,
  Eye,
  EyeOff,
  KeyRound,
  LockOpen,
  RefreshCw,
  Search,
  ShieldAlert,
  Sparkles,
  Trash2,
  Unlock,
  Wand2,
} from "lucide-react";
import { toast } from "sonner";
import * as api from "@/lib/api";
import { useApp } from "@/lib/store";
import { cn, errMsg } from "@/lib/utils";
import { formatBytes, useI18n } from "@/lib/i18n";
import { Dialog } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  filePath: string | null;
  fileName: string;
  gameId?: string | null;
  initialSpec?: api.DecryptSpec | null;
  onUnlocked: (doc: api.SaveDocument, spec: api.DecryptSpec) => void;
}

const DEFAULT_SPEC: api.DecryptSpec = {
  algorithm: "unityEs3",
  key: "",
  keyEncoding: "utf8",
  padding: "pkcs7",
  ivMode: "prepended",
  ivHex: "",
  headerSkip: 0,
  shift: 0,
  unwrapOuterText: true,
};

type PresetId = "es3" | "ue_ecb" | "ue_cbc" | "ue_header" | "xor" | "godot" | "xbox_wgs" | "chacha";

export function DecryptDialog({ open, onOpenChange, filePath, fileName, gameId, initialSpec, onUnlocked }: Props) {
  const { settings, saveCryptoSpec, deleteCryptoSpec } = useApp();
  const { t } = useI18n();
  const [analysis, setAnalysis] = useState<api.EncryptionAnalysis | null>(null);
  const [analyzing, setAnalyzing] = useState(false);
  const [spec, setSpec] = useState<api.DecryptSpec>(initialSpec ?? DEFAULT_SPEC);
  const [showKey, setShowKey] = useState(false);
  const [testing, setTesting] = useState(false);
  const [preview, setPreview] = useState<api.DecryptedPreview | null>(null);
  const [errorText, setErrorText] = useState<string | null>(null);
  const [cribText, setCribText] = useState("");
  const [cribBusy, setCribBusy] = useState(false);
  const [cribCandidates, setCribCandidates] = useState<api.AutoCandidate[]>([]);
  const [profileName, setProfileName] = useState("");
  const [autoAllBusy, setAutoAllBusy] = useState(false);
  const [autoAllCandidates, setAutoAllCandidates] = useState<api.AutoCandidate[]>([]);

  const savedSpecs = Object.entries(settings.savedCryptoSpecs ?? {});
  const keychainKey = profileName.trim() || (gameId ? `${gameId}:${fileName}` : fileName);

  const runAnalysis = useCallback(async (path: string) => {
    setAnalyzing(true);
    setErrorText(null);
    setCribCandidates([]);
    setAutoAllCandidates([]);
    try {
      const [res, found] = await Promise.all([
        api.analyzeSaveEncryption(path),
        api.autoDecryptAll(path).catch(() => [] as api.AutoCandidate[]),
      ]);
      setAnalysis(res);
      setAutoAllCandidates(found);
    } catch (e) {
      setAnalysis(null);
      setErrorText(errMsg(e));
    } finally {
      setAnalyzing(false);
    }
  }, []);

  const handleAutoDecryptAll = async () => {
    if (!filePath) return;
    setAutoAllBusy(true);
    setErrorText(null);
    try {
      const found = await api.autoDecryptAll(filePath, spec.key.trim() || undefined);
      setAutoAllCandidates(found);
      if (found.length === 0) {
        toast.info(t("decrypt.noCandidateAfterAll"));
      } else {
        setSpec(found[0].spec);
        toast.success(t("decrypt.autoFound", { count: found.length }));
      }
    } catch (e) {
      setErrorText(errMsg(e));
    } finally {
      setAutoAllBusy(false);
    }
  };

  useEffect(() => {
    if (open && filePath) {
      setPreview(null);
      setErrorText(null);
      const saved = settings.savedCryptoSpecs?.[`${gameId ?? ""}:${fileName}`] ?? settings.savedCryptoSpecs?.[fileName];
      if (initialSpec) setSpec(initialSpec);
      else if (saved) setSpec(saved);
      void runAnalysis(filePath);
    }
  }, [open, filePath, fileName, gameId, initialSpec, settings.savedCryptoSpecs, runAnalysis]);

  const applyPreset = (id: PresetId) => {
    setPreview(null);
    setErrorText(null);
    switch (id) {
      case "es3":
        setSpec({ ...DEFAULT_SPEC, algorithm: "unityEs3", keyEncoding: "utf8", ivMode: "prepended", padding: "pkcs7" });
        break;
      case "ue_ecb":
        setSpec({ ...DEFAULT_SPEC, algorithm: "aesEcb", keyEncoding: "hex", ivMode: "zero", padding: "pkcs7" });
        break;
      case "ue_cbc":
        setSpec({ ...DEFAULT_SPEC, algorithm: "aesCbc", keyEncoding: "hex", ivMode: "prepended", padding: "pkcs7" });
        break;
      case "ue_header":
        setSpec({ ...DEFAULT_SPEC, algorithm: "headerOnly", headerSkip: 16 });
        break;
      case "xor":
        setSpec({ ...DEFAULT_SPEC, algorithm: "xor", keyEncoding: "utf8" });
        break;
      case "godot":
        setSpec({ ...DEFAULT_SPEC, algorithm: "aesCfb", keyEncoding: "md5", ivMode: "prepended", padding: "none" });
        break;
      case "xbox_wgs":
        setSpec({ ...DEFAULT_SPEC, algorithm: "aesCbc", keyEncoding: "utf8", ivMode: "zero", padding: "pkcs7", headerSkip: 0 });
        break;
      case "chacha":
        setSpec({ ...DEFAULT_SPEC, algorithm: "chaCha20", keyEncoding: "sha256", ivMode: "prepended", padding: "none" });
        break;
    }
  };

  const handleTest = async (targetSpec = spec) => {
    if (!filePath) return;
    setTesting(true);
    setErrorText(null);
    try {
      const res = await api.decryptSavePreview(filePath, targetSpec);
      setPreview(res);
      if (res.document.format === "binary" && !res.textPreview) {
        toast.info(t("decrypt.testedBinary"));
      } else {
        toast.success(t("decrypt.testedSuccess", { format: res.detectedFormat.toUpperCase() }));
      }
    } catch (e) {
      setPreview(null);
      setErrorText(errMsg(e));
    } finally {
      setTesting(false);
    }
  };

  const handleCribSearch = async () => {
    if (!filePath || !cribText.trim()) return;
    setCribBusy(true);
    setErrorText(null);
    try {
      const found = await api.crackXorWithCrib(filePath, cribText.trim(), spec.headerSkip);
      setCribCandidates(found);
      if (found.length === 0) {
        toast.info(t("decrypt.cribNone"));
      } else {
        toast.success(t("decrypt.autoFound", { count: found.length }));
      }
    } catch (e) {
      setErrorText(errMsg(e));
    } finally {
      setCribBusy(false);
    }
  };

  const handleUseCandidate = async (c: api.AutoCandidate) => {
    if (!filePath) return;
    setSpec(c.spec);
    setTesting(true);
    setErrorText(null);
    try {
      const res = await api.decryptSavePreview(filePath, c.spec);
      onUnlocked(res.document, c.spec);
      onOpenChange(false);
      toast.success(t("decrypt.unlockedToast", { format: res.detectedFormat.toUpperCase() }));
    } catch (e) {
      setErrorText(errMsg(e));
    } finally {
      setTesting(false);
    }
  };

  const handleApplyPreview = () => {
    if (!preview) return;
    onUnlocked(preview.document, spec);
    onOpenChange(false);
    toast.success(t("decrypt.unlockedToast", { format: preview.detectedFormat.toUpperCase() }));
  };

  const handleSaveToKeychain = () => {
    if (!keychainKey) return;
    saveCryptoSpec(keychainKey, spec);
    toast.success(t("decrypt.keychainSaved", { name: keychainKey }));
  };

  const needsKey = !["headerOnly", "bitNot", "byteShift", "rotateBits", "byteSwap"].includes(spec.algorithm);
  const needsIv = ["aesCbc", "aesCtr", "aesCfb", "chaCha20", "xteaCbc", "desCbc", "tripleDesCbc", "blowfishCbc"].includes(spec.algorithm);
  const needsPadding = ["aesEcb", "aesCbc", "xteaCbc", "desCbc", "tripleDesCbc", "blowfishEcb", "blowfishCbc"].includes(spec.algorithm);

  const entropyPct = analysis ? Math.min(100, Math.round((analysis.entropy / 8) * 100)) : 0;
  const mergedMap = new Map<string, api.AutoCandidate>();
  for (const c of [...autoAllCandidates, ...(analysis?.candidates ?? []), ...cribCandidates]) {
    const existing = mergedMap.get(c.id);
    if (!existing || c.confidence > existing.confidence) mergedMap.set(c.id, c);
  }
  const allCandidates = [...mergedMap.values()].sort(
    (a, b) => b.confidence - a.confidence || b.fieldCount - a.fieldCount,
  );
  const isProprietaryStream =
    !!analysis && analysis.entropy >= 7.6 && !analysis.aesBlockAligned && !analysis.aesMinusIvAligned && allCandidates.length === 0;

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("decrypt.title")}
      description={fileName}
      className="w-[min(800px,95vw)] max-h-[88vh] flex flex-col overflow-hidden"
    >
      <div className="min-h-0 flex-1 space-y-4 overflow-y-auto pr-2 pb-2">
        {/* Diagnostics bar */}
        <div className="rounded-2xl border border-ink/10 bg-well p-3.5 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-xs font-semibold text-fg-soft">
              <Cpu size={14} className="text-accent-soft" />
              <span>{t("decrypt.diagTitle")}</span>
            </div>
            {filePath && (
              <div className="flex flex-wrap items-center gap-1.5">
                <Button
                  variant="primary"
                  size="sm"
                  className="h-7 text-xs gap-1.5"
                  disabled={autoAllBusy || analyzing}
                  onClick={() => void handleAutoDecryptAll()}
                >
                  <Wand2 size={12} className={autoAllBusy ? "animate-spin" : ""} />
                  {autoAllBusy ? t("decrypt.autoAllRunning") : t("decrypt.autoAllBtn")}
                </Button>
                <Button variant="ghost" size="sm" className="h-7 text-xs gap-1" disabled={analyzing || autoAllBusy} onClick={() => void runAnalysis(filePath)}>
                  <RefreshCw size={12} className={analyzing ? "animate-spin" : ""} />
                  {t("decrypt.reanalyze")}
                </Button>
              </div>
            )}
          </div>

          {analysis ? (
            <div className="space-y-2.5">
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 text-xs">
                <div className="rounded-xl border border-ink/10 bg-surface/60 px-2.5 py-2">
                  <span className="text-[11px] text-fg-faint block">{t("decrypt.size")}</span>
                  <span className="font-mono font-semibold text-fg">{formatBytes(analysis.fileSize)}</span>
                </div>
                <div className="rounded-xl border border-ink/10 bg-surface/60 px-2.5 py-2">
                  <span className="text-[11px] text-fg-faint block">{t("decrypt.entropy")}</span>
                  <span className="font-mono font-semibold text-fg">{analysis.entropy.toFixed(2)} / 8.00</span>
                </div>
                <div className="rounded-xl border border-ink/10 bg-surface/60 px-2.5 py-2">
                  <span className="text-[11px] text-fg-faint block">{t("decrypt.alignment")}</span>
                  <span className="font-medium text-fg">
                    {analysis.aesBlockAligned
                      ? t("decrypt.aesAligned")
                      : analysis.aesMinusIvAligned
                      ? t("decrypt.es3Aligned")
                      : t("decrypt.streamAligned")}
                  </span>
                </div>
                <div className="rounded-xl border border-ink/10 bg-surface/60 px-2.5 py-2">
                  <span className="text-[11px] text-fg-faint block">{t("decrypt.outerLayer")}</span>
                  <span className="font-medium text-fg">{analysis.outerEncoding ?? t("decrypt.none")}</span>
                </div>
              </div>

              <div className="h-1.5 w-full overflow-hidden rounded-full bg-ink/10">
                <div
                  className={cn(
                    "h-full rounded-full transition-all duration-300",
                    analysis.entropy > 7.2 ? "bg-amber-400" : "bg-accent-soft",
                  )}
                  style={{ width: `${entropyPct}%` }}
                />
              </div>

              {analysis.headHex && (
                <div className="rounded-xl border border-ink/10 bg-surface/50 px-2.5 py-2 font-mono text-[11px] text-fg-muted space-y-0.5">
                  <div className="flex items-center justify-between text-[10px] uppercase tracking-wider text-fg-faint">
                    <span>{t("decrypt.headBytes")}</span>
                    <span>ASCII: {analysis.headAscii.slice(0, 24)}</span>
                  </div>
                  <p className="truncate text-fg-soft" title={analysis.headHex}>{analysis.headHex}</p>
                </div>
              )}

              {analysis.embeddedSignatures.length > 0 && (
                <p className="text-xs text-accent-soft font-mono">
                  {t("decrypt.signaturesFound")}: {analysis.embeddedSignatures.join(" · ")}
                </p>
              )}

              {isProprietaryStream && (
                <p className="rounded-xl border border-amber-500/25 bg-amber-500/10 px-3 py-2 text-xs text-amber-800 dark:text-amber-200/90 leading-relaxed">
                  {t("decrypt.proprietaryHint")}
                </p>
              )}
            </div>
          ) : (
            <p className="text-xs text-fg-muted">{analyzing ? t("common.loading") : "—"}</p>
          )}
        </div>

        {/* Auto-cracked candidates */}
        {allCandidates.length > 0 && (
          <div className="rounded-2xl border border-accent/35 bg-accent/10 p-3.5 space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs font-semibold text-accent-soft">
              <span className="flex items-center gap-2">
                <Wand2 size={14} />
                <span>{t("decrypt.autoFound", { count: allCandidates.length })}</span>
              </span>
              <Button
                variant="primary"
                size="sm"
                className="h-7 text-xs gap-1.5"
                disabled={testing}
                onClick={() => void handleUseCandidate(allCandidates[0])}
              >
                <Sparkles size={12} />
                {t("decrypt.useBestBtn")} ({allCandidates[0].confidence}%)
              </Button>
            </div>
            <div className="space-y-2">
              {allCandidates.map((c, idx) => (
                <div
                  key={c.id}
                  className={cn(
                    "flex flex-wrap items-center justify-between gap-3 rounded-xl border bg-surface/80 px-3 py-2.5",
                    idx === 0 ? "border-accent/50 ring-1 ring-accent/25" : "border-accent/25",
                  )}
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2 flex-wrap">
                      {idx === 0 && (
                        <span className="inline-flex items-center gap-1 rounded-md bg-emerald-500/15 border border-emerald-500/30 px-1.5 py-0.5 text-[10px] font-bold text-emerald-500">
                          ★ {t("decrypt.bestMatch")}
                        </span>
                      )}
                      <span className="text-sm font-semibold text-fg">{c.title}</span>
                      <span className="rounded-md bg-accent/20 px-1.5 py-0.5 text-[10px] font-bold uppercase text-accent-soft">
                        {c.detectedFormat}
                      </span>
                      <span className="text-[11px] text-fg-muted">
                        {c.fieldCount} {t("decrypt.fieldsCount")} · {c.confidence}%
                      </span>
                    </div>
                    <p className="text-xs text-fg-muted mt-0.5">{c.detail}</p>
                  </div>
                  <Button variant={idx === 0 ? "primary" : "glass"} size="sm" disabled={testing} onClick={() => void handleUseCandidate(c)}>
                    <Unlock size={14} />
                    {t("decrypt.unlockAndEdit")}
                  </Button>
                </div>
              ))}
            </div>
          </div>
        )}

        {/* Crypto Keychain */}
        {savedSpecs.length > 0 && (
          <div className="rounded-2xl border border-ink/10 bg-well/60 p-3 space-y-2">
            <div className="flex items-center gap-2 text-xs font-semibold text-fg-soft">
              <KeyRound size={13} className="text-accent-soft" />
              <span>{t("decrypt.keychainTitle")}</span>
            </div>
            <div className="flex flex-wrap gap-1.5">
              {savedSpecs.map(([k, savedSpec]) => (
                <div
                  key={k}
                  className="inline-flex items-center gap-1 rounded-xl border border-ink/10 bg-surface/80 pl-2.5 pr-1 py-1 text-xs"
                >
                  <button
                    type="button"
                    onClick={() => {
                      setSpec(savedSpec);
                      setPreview(null);
                      setErrorText(null);
                      toast.info(t("decrypt.keychainLoaded", { name: k }));
                    }}
                    className="font-medium text-fg hover:text-accent cursor-pointer"
                  >
                    {k} ({savedSpec.algorithm})
                  </button>
                  <button
                    type="button"
                    onClick={() => deleteCryptoSpec(k)}
                    className="rounded p-0.5 text-fg-muted hover:text-rose-500"
                    aria-label={t("common.delete")}
                  >
                    <Trash2 size={11} />
                  </button>
                </div>
              ))}
            </div>
          </div>
        )}

        {/* Engine Presets */}
        <div>
          <p className="mb-2 text-xs font-semibold uppercase tracking-wider text-fg-faint">{t("decrypt.presets")}</p>
          <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
            {(
              [
                { id: "es3", title: "Unity Easy Save 3", sub: "AES-128-CBC + PBKDF2" },
                { id: "ue_ecb", title: "Unreal Engine ECB", sub: "AES-256-ECB (GVAS)" },
                { id: "ue_cbc", title: "Unreal Engine CBC", sub: "AES-256-CBC + IV" },
                { id: "ue_header", title: "Unreal / Custom Header", sub: "Skip N bytes → GVAS/Zlib" },
                { id: "xor", title: "Unity / Indie XOR", sub: "1-byte or multi-byte key" },
                { id: "godot", title: "Godot / Custom Stream", sub: "AES-CFB / MD5" },
                { id: "xbox_wgs", title: "Xbox PC / MS Store", sub: "WGS / AES-CBC (Zero IV)" },
                { id: "chacha", title: "ChaCha20 Stream", sub: "12B Nonce + Key/SHA-256" },
              ] as { id: PresetId; title: string; sub: string }[]
            ).map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => applyPreset(p.id)}
                className="rounded-xl border border-ink/10 bg-well px-3 py-2 text-left transition-all hover:border-accent/45 hover:bg-accent/10 cursor-pointer"
              >
                <p className="text-xs font-semibold text-fg truncate">{p.title}</p>
                <p className="text-[10px] text-fg-muted truncate mt-0.5">{p.sub}</p>
              </button>
            ))}
          </div>
        </div>

        {/* Known-Plaintext XOR Attack */}
        <div className="rounded-2xl border border-ink/10 bg-well/50 p-3 space-y-2">
          <div className="flex items-center gap-2 text-xs font-semibold text-fg-soft">
            <Search size={13} className="text-accent-soft" />
            <span>{t("decrypt.cribTitle")}</span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <input
              className="field-input h-8 flex-1 min-w-[200px] text-xs font-mono"
              placeholder={t("decrypt.cribPh")}
              value={cribText}
              onChange={(e) => setCribText(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && void handleCribSearch()}
            />
            <Button
              type="button"
              variant="glass"
              size="sm"
              disabled={cribBusy || cribText.trim().length < 4}
              onClick={() => void handleCribSearch()}
            >
              <Wand2 size={13} className="text-accent-soft" />
              {cribBusy ? t("editor.analyzing") : t("decrypt.cribBtn")}
            </Button>
          </div>
        </div>

        {/* Manual Configuration */}
        <div className="rounded-2xl border border-ink/10 bg-well/60 p-3.5 space-y-3">
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label className="mb-1 block text-xs font-medium text-fg-muted">{t("decrypt.algorithm")}</label>
              <select
                className="field-input h-9 py-0 text-xs"
                value={spec.algorithm}
                onChange={(e) => setSpec((s) => ({ ...s, algorithm: e.target.value as api.CipherAlgorithm }))}
              >
                <option value="unityEs3">Unity Easy Save 3 (AES-128-CBC + PBKDF2)</option>
                <option value="aesEcb">AES-128/192/256 ECB (Unreal Engine)</option>
                <option value="aesCbc">AES-128/192/256 CBC (Xbox / Unity / Unreal)</option>
                <option value="aesCfb">AES-128/192/256 CFB (Godot / Custom)</option>
                <option value="aesCtr">AES-128/192/256 CTR</option>
                <option value="chaCha20">ChaCha20 (256-bit Stream Cipher)</option>
                <option value="xteaCbc">XTEA CBC (64-bit Block / Indie & Console)</option>
                <option value="blowfishCbc">Blowfish CBC (64-bit Block)</option>
                <option value="blowfishEcb">Blowfish ECB (64-bit Block)</option>
                <option value="tripleDesCbc">Triple-DES / 3DES CBC (Legacy Windows)</option>
                <option value="desCbc">DES CBC (64-bit Legacy)</option>
                <option value="xor">XOR (1-byte / Repeating key)</option>
                <option value="rollingXor">Rolling XOR (Key + Offset Counter)</option>
                <option value="rc4">RC4 Stream Cipher</option>
                <option value="headerOnly">Header Skip Only (Unreal/Unity Prefix)</option>
                <option value="rotateBits">Bitwise Rotation (ROR / ROL)</option>
                <option value="byteSwap">Byte Swap (16 / 32-bit Endian)</option>
                <option value="byteShift">Byte Shift (ROT / Caesar)</option>
                <option value="bitNot">Bitwise NOT (0xFF)</option>
              </select>
            </div>

            {needsKey && (
              <div>
                <label className="mb-1 block text-xs font-medium text-fg-muted">{t("decrypt.keyEncoding")}</label>
                <select
                  className="field-input h-9 py-0 text-xs"
                  value={spec.keyEncoding}
                  disabled={spec.algorithm === "unityEs3"}
                  onChange={(e) => setSpec((s) => ({ ...s, keyEncoding: e.target.value as api.KeyEncoding }))}
                >
                  <option value="utf8">{t("decrypt.encUtf8")}</option>
                  <option value="hex">{t("decrypt.encHex")}</option>
                  <option value="sha256">{t("decrypt.encSha256")}</option>
                  <option value="md5">{t("decrypt.encMd5")}</option>
                </select>
              </div>
            )}
          </div>

          {needsKey && (
            <div>
              <label className="mb-1 block text-xs font-medium text-fg-muted">{t("decrypt.keyLabel")}</label>
              <div className="relative">
                <KeyRound size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-fg-faint" />
                <input
                  type={showKey ? "text" : "password"}
                  className="field-input pl-9 pr-9 font-mono text-xs"
                  placeholder={spec.keyEncoding === "hex" ? "0123456789ABCDEF..." : t("decrypt.keyPh")}
                  value={spec.key}
                  onChange={(e) => setSpec((s) => ({ ...s, key: e.target.value }))}
                />
                <button
                  type="button"
                  onClick={() => setShowKey((v) => !v)}
                  className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded p-1 text-fg-muted hover:text-fg"
                  aria-label={showKey ? t("decrypt.hideKey") : t("decrypt.showKey")}
                  title={showKey ? t("decrypt.hideKey") : t("decrypt.showKey")}
                >
                  {showKey ? <EyeOff size={14} /> : <Eye size={14} />}
                </button>
              </div>
            </div>
          )}

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            {needsIv && (
              <div>
                <label className="mb-1 block text-xs font-medium text-fg-muted">{t("decrypt.ivMode")}</label>
                <select
                  className="field-input h-9 py-0 text-xs"
                  value={spec.ivMode}
                  onChange={(e) => setSpec((s) => ({ ...s, ivMode: e.target.value as api.IvMode }))}
                >
                  <option value="prepended">{t("decrypt.ivPrepended")}</option>
                  <option value="zero">{t("decrypt.ivZero")}</option>
                  <option value="hex">{t("decrypt.ivHex")}</option>
                </select>
              </div>
            )}

            {needsPadding && (
              <div>
                <label className="mb-1 block text-xs font-medium text-fg-muted">{t("decrypt.padding")}</label>
                <select
                  className="field-input h-9 py-0 text-xs"
                  value={spec.padding}
                  onChange={(e) => setSpec((s) => ({ ...s, padding: e.target.value as api.PaddingMode }))}
                >
                  <option value="pkcs7">PKCS#7</option>
                  <option value="zero">Zero Padding</option>
                  <option value="none">{t("decrypt.none")}</option>
                </select>
              </div>
            )}

            <div>
              <label className="mb-1 block text-xs font-medium text-fg-muted">{t("decrypt.headerSkip")}</label>
              <input
                type="number"
                min={0}
                className="field-input h-9 text-xs font-mono tabular-nums"
                value={spec.headerSkip}
                onChange={(e) => setSpec((s) => ({ ...s, headerSkip: Math.max(0, Number(e.target.value) || 0) }))}
              />
            </div>

            {(spec.algorithm === "byteShift" || spec.algorithm === "rotateBits" || spec.algorithm === "byteSwap") && (
              <div>
                <label className="mb-1 block text-xs font-medium text-fg-muted">{t("decrypt.shift")}</label>
                <input
                  type="number"
                  min={0}
                  max={255}
                  className="field-input h-9 text-xs font-mono tabular-nums"
                  value={spec.shift}
                  onChange={(e) => setSpec((s) => ({ ...s, shift: Math.min(255, Math.max(0, Number(e.target.value) || 0)) }))}
                />
              </div>
            )}
          </div>

          {needsIv && spec.ivMode === "hex" && (
            <div>
              <label className="mb-1 block text-xs font-medium text-fg-muted">{t("decrypt.ivHexLabel")}</label>
              <input
                className="field-input font-mono text-xs"
                placeholder="32 hex chars (16 bytes)"
                value={spec.ivHex}
                onChange={(e) => setSpec((s) => ({ ...s, ivHex: e.target.value }))}
              />
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
            <label className="flex items-center gap-2 text-xs text-fg-muted cursor-pointer">
              <input
                type="checkbox"
                checked={spec.unwrapOuterText}
                onChange={(e) => setSpec((s) => ({ ...s, unwrapOuterText: e.target.checked }))}
                className="rounded border-ink/20 text-accent focus:ring-accent"
              />
              <span>{t("decrypt.unwrapOuter")}</span>
            </label>

            <div className="flex flex-wrap items-center gap-2">
              <div className="flex items-center gap-1.5">
                <input
                  className="field-input h-8 w-36 text-xs"
                  placeholder={t("decrypt.keychainSavePh")}
                  value={profileName}
                  onChange={(e) => setProfileName(e.target.value)}
                />
                <Button variant="ghost" size="sm" type="button" onClick={handleSaveToKeychain} title={t("decrypt.keychainSaveBtn")}>
                  <BookmarkPlus size={14} className="text-accent-soft" />
                  <span className="hidden sm:inline">{t("decrypt.keychainSaveBtn")}</span>
                </Button>
              </div>
              <Button variant="glass" size="sm" disabled={testing || !filePath} onClick={() => void handleTest()}>
                <Sparkles size={14} className="text-accent-soft" />
                {testing ? t("editor.analyzing") : t("decrypt.testBtn")}
              </Button>
            </div>
          </div>
        </div>

        {/* Error feedback */}
        {errorText && (
          <div className="flex items-start gap-2 rounded-xl border border-rose-500/35 bg-rose-500/10 p-3 text-xs text-rose-700 dark:text-rose-200">
            <ShieldAlert size={15} className="mt-0.5 shrink-0" />
            <span>{errorText}</span>
          </div>
        )}

        {/* Decrypted Preview */}
        {preview && (
          <div className="rounded-2xl border border-accent/35 bg-accent/5 p-3.5 space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <CheckCircle2 size={15} className="text-accent-soft" />
                <span className="text-xs font-semibold text-fg">{t("decrypt.previewTitle")}</span>
                <span className="rounded-md bg-accent/20 px-2 py-0.5 text-[11px] font-bold uppercase text-accent-soft">
                  {preview.detectedFormat}
                </span>
                <span className="text-xs text-fg-muted">
                  {preview.document.fields.length} {t("decrypt.fieldsCount")}
                </span>
              </div>
              {preview.postLayers.length > 0 && (
                <span className="text-[11px] font-mono text-fg-muted">
                  + {preview.postLayers.join(" › ")}
                </span>
              )}
            </div>

            <pre className="max-h-36 overflow-auto rounded-xl border border-ink/10 bg-well p-2.5 font-mono text-[11px] text-fg-soft whitespace-pre-wrap break-all">
              {preview.textPreview ?? preview.hexPreview}
            </pre>
          </div>
        )}
      </div>

      <div className="mt-4 shrink-0 flex items-center justify-end gap-2 border-t border-ink/10 pt-3">
        <Button variant="ghost" size="sm" onClick={() => onOpenChange(false)}>
          {t("common.cancel")}
        </Button>
        <Button variant="primary" size="sm" disabled={!preview} onClick={handleApplyPreview}>
          <LockOpen size={14} />
          {t("decrypt.loadEditor")}
        </Button>
      </div>
    </Dialog>
  );
}
