import * as api from "./api";

export const APP_VERSION = "0.1.3";
const LAST_CHECK_KEY = "savevault.last_update_check";
const REPO = "MohamedDaboub/save-vault";

export interface RunningReleaseInfo {
  version: string;
  name: string;
  publishedAt: string;
  htmlUrl: string;
  notes: string;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  installKind: api.InstallKind;
  releaseName: string;
  releaseUrl: string;
  downloadUrl: string | null;
  assetName: string | null;
  sha256: string | null;
  publishedAt: string;
  notes: string;
  checkedAt: number;
  runningRelease: RunningReleaseInfo | null;
}

interface GhAsset {
  name: string;
  browser_download_url: string;
  digest?: string | null;
}

interface GhRelease {
  tag_name: string;
  name: string | null;
  html_url: string;
  prerelease: boolean;
  draft: boolean;
  published_at: string;
  body: string | null;
  assets: GhAsset[];
}

function parseSemver(raw: string): [number, number, number, boolean] {
  const clean = raw.trim().replace(/^v/i, "");
  const [core, pre] = clean.split("-", 2);
  const parts = core.split(".").map((n) => parseInt(n, 10) || 0);
  return [parts[0] ?? 0, parts[1] ?? 0, parts[2] ?? 0, Boolean(pre)];
}

export function isNewerVersion(candidate: string, current: string): boolean {
  const [a1, a2, a3, aPre] = parseSemver(candidate);
  const [b1, b2, b3, bPre] = parseSemver(current);
  if (a1 !== b1) return a1 > b1;
  if (a2 !== b2) return a2 > b2;
  if (a3 !== b3) return a3 > b3;
  if (bPre && !aPre) return true;
  return false;
}

function sameBaseVersion(a: string, b: string): boolean {
  const [a1, a2, a3] = parseSemver(a);
  const [b1, b2, b3] = parseSemver(b);
  return a1 === b1 && a2 === b2 && a3 === b3;
}

function pickInstallerAsset(assets: GhAsset[], installKind: api.InstallKind): GhAsset | null {
  const setup = assets.find((a) => /-setup\.exe$/i.test(a.name));
  const msi = assets.find((a) => /\.msi$/i.test(a.name));
  const portable = assets.find((a) => /\.exe$/i.test(a.name) && !/-setup\.exe$/i.test(a.name));
  if (installKind === "portable") {
    return portable ?? setup ?? msi ?? null;
  }
  if (installKind === "msi") {
    return msi ?? setup ?? portable ?? null;
  }
  return setup ?? msi ?? portable ?? null;
}

function extractSha256(asset: GhAsset | null): string | null {
  const raw = asset?.digest?.trim();
  if (!raw) return null;
  const hex = raw.replace(/^sha256:/i, "").toLowerCase();
  return /^[0-9a-f]{64}$/.test(hex) ? hex : null;
}

export function loadLastUpdateCheck(): number | null {
  try {
    const raw = localStorage.getItem(LAST_CHECK_KEY);
    if (!raw) return null;
    const n = Number(raw);
    return Number.isFinite(n) && n > 0 ? n : null;
  } catch {
    return null;
  }
}

export async function checkForAppUpdate(): Promise<UpdateCheckResult | null> {
  let currentVersion = APP_VERSION;
  let installKind: api.InstallKind = "portable";
  try {
    const info = await api.getAppInfo();
    if (info.version) currentVersion = info.version;
    installKind = info.installKind;
  } catch {}

  const res = await fetch(`https://api.github.com/repos/${REPO}/releases?per_page=10`, {
    headers: { Accept: "application/vnd.github+json" },
  });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status}`);
  }
  const list: GhRelease[] = await res.json();
  const valid = list.filter((r) => !r.draft && !r.prerelease);
  const picked = valid[0];
  if (!picked) return null;

  const checkedAt = Math.floor(Date.now() / 1000);
  try {
    localStorage.setItem(LAST_CHECK_KEY, String(checkedAt));
  } catch {}

  const latestVersion = picked.tag_name.replace(/^v/i, "");
  const hasUpdate = isNewerVersion(latestVersion, currentVersion);
  const asset = pickInstallerAsset(picked.assets ?? [], installKind);

  const runningGh = valid.find((r) => sameBaseVersion(r.tag_name, currentVersion));
  const runningRelease: RunningReleaseInfo | null = runningGh
    ? {
        version: runningGh.tag_name.replace(/^v/i, ""),
        name: runningGh.name || runningGh.tag_name,
        publishedAt: runningGh.published_at,
        htmlUrl: runningGh.html_url,
        notes: (runningGh.body ?? "").trim(),
      }
    : null;

  return {
    currentVersion,
    latestVersion,
    hasUpdate,
    installKind,
    releaseName: picked.name || picked.tag_name,
    releaseUrl: picked.html_url,
    downloadUrl: asset?.browser_download_url ?? null,
    assetName: asset?.name ?? null,
    sha256: extractSha256(asset),
    publishedAt: picked.published_at,
    notes: (picked.body ?? "").trim(),
    checkedAt,
    runningRelease,
  };
}
