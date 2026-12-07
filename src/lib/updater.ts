export const APP_VERSION = "0.1.2";

export type UpdateChannel = "stable" | "night";

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  channel: UpdateChannel;
  releaseName: string;
  releaseUrl: string;
  downloadUrl: string | null;
  publishedAt: string;
  prerelease: boolean;
  notes: string;
}

interface GhAsset {
  name: string;
  browser_download_url: string;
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

export function isNewerVersion(candidate: string, current: string, allowPreSameBase: boolean): boolean {
  const [a1, a2, a3, aPre] = parseSemver(candidate);
  const [b1, b2, b3, bPre] = parseSemver(current);
  if (a1 !== b1) return a1 > b1;
  if (a2 !== b2) return a2 > b2;
  if (a3 !== b3) return a3 > b3;
  // Une version stable (sans suffixe) prime sur une pré-version de même numéro
  if (bPre && !aPre) return true;
  if (allowPreSameBase && aPre) return candidate.replace(/^v/i, "") !== current.replace(/^v/i, "");
  return false;
}

function pickInstallerAsset(assets: GhAsset[]): string | null {
  const ua = typeof navigator !== "undefined" ? navigator.userAgent.toLowerCase() : "";
  if (ua.includes("mac")) {
    return assets.find((a) => /\.dmg$/i.test(a.name))?.browser_download_url ?? null;
  }
  if (ua.includes("linux")) {
    return assets.find((a) => /\.(appimage|deb)$/i.test(a.name))?.browser_download_url ?? null;
  }
  return (
    assets.find((a) => /-setup\.exe$/i.test(a.name))?.browser_download_url ??
    assets.find((a) => /\.msi$/i.test(a.name))?.browser_download_url ??
    assets.find((a) => /\.exe$/i.test(a.name))?.browser_download_url ??
    null
  );
}

export async function checkForAppUpdate(channel: UpdateChannel): Promise<UpdateCheckResult | null> {
  const res = await fetch("https://api.github.com/repos/MohamedDaboub/save-vault/releases?per_page=10", {
    headers: { Accept: "application/vnd.github+json" },
  });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status}`);
  }
  const list: GhRelease[] = await res.json();
  const valid = list.filter((r) => !r.draft && (channel === "night" || !r.prerelease));
  const picked = valid[0];
  if (!picked) return null;

  const latestVersion = picked.tag_name.replace(/^v/i, "");
  const hasUpdate = isNewerVersion(latestVersion, APP_VERSION, channel === "night");
  return {
    currentVersion: APP_VERSION,
    latestVersion,
    hasUpdate,
    channel,
    releaseName: picked.name || picked.tag_name,
    releaseUrl: picked.html_url,
    downloadUrl: pickInstallerAsset(picked.assets ?? []),
    publishedAt: picked.published_at,
    prerelease: picked.prerelease,
    notes: picked.body ?? "",
  };
}
