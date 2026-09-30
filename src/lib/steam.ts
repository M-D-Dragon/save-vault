import { useEffect, useState } from "react";

const CACHE_KEY = "savevault.steam_apps";

function getCachedApps(): Record<string, number | null> {
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    return raw ? JSON.parse(raw) : {};
  } catch {
    return {};
  }
}

function setCachedApp(name: string, appId: number | null) {
  try {
    const current = getCachedApps();
    current[name.toLowerCase().trim()] = appId;
    localStorage.setItem(CACHE_KEY, JSON.stringify(current));
  } catch {
    // ignore
  }
}

export function getSteamHeaderUrl(appId: number): string {
  return `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/${appId}/header.jpg`;
}

export function useSteamCover(gameName: string, steamAppId?: number | null) {
  const [coverUrl, setCoverUrl] = useState<string | null>(() => {
    if (steamAppId) return getSteamHeaderUrl(steamAppId);
    const cached = getCachedApps()[gameName.toLowerCase().trim()];
    return cached ? getSteamHeaderUrl(cached) : null;
  });

  useEffect(() => {
    if (steamAppId) {
      setCoverUrl(getSteamHeaderUrl(steamAppId));
      return;
    }

    const key = gameName.toLowerCase().trim();
    const cached = getCachedApps();
    if (key in cached) {
      const id = cached[key];
      setCoverUrl(id ? getSteamHeaderUrl(id) : null);
      return;
    }

    let active = true;
    const cleanName = gameName.replace(/\(.*?\)/g, "").trim();

    fetch(`https://store.steampowered.com/api/storesearch/?term=${encodeURIComponent(cleanName)}&l=english&cc=US`)
      .then((res) => {
        if (!res.ok) throw new Error("Erreur de recherche Steam");
        return res.json();
      })
      .then((data: { total?: number; items?: Array<{ id: number; name: string }> }) => {
        if (!active) return;
        if (data && data.total && data.items && data.items.length > 0) {
          const matched = data.items[0];
          setCachedApp(key, matched.id);
          setCoverUrl(getSteamHeaderUrl(matched.id));
        } else {
          setCachedApp(key, null);
          setCoverUrl(null);
        }
      })
      .catch(() => {
        if (!active) return;
        setCoverUrl(null);
      });

    return () => {
      active = false;
    };
  }, [gameName, steamAppId]);

  return coverUrl;
}
