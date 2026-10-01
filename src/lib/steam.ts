import { useEffect, useState } from "react";

const CACHE_KEY = "savevault.steam_apps";

/** Alias immédiats pour les jeux courants et les variantes de dossiers. */
const COMMON_ALIASES: Record<string, number> = {
  "bramble tmk": 1623940,
  "bramble": 1623940,
  "bramble: the mountain king": 1623940,
  "bramble the mountain king": 1623940,
  "the wind road": 1264670,
  "yes, your grace": 1115690,
  "yes your grace": 1115690,
  "doki doki literature club plus": 1388880,
  "doki doki literature club plus!": 1388880,
  "warm snow": 1296830,
  "warmsnow": 1296830,
  "brotato": 1942280,
  "botanicula": 207690,
  "bloons td 6": 960090,
  "bloons td6": 960090,
  "bloonstd6": 960090,
  "attack on titan 2": 601050,
  "attack on titan2 aot2": 601050,
  "attack on titan 2 - a.o.t.2": 601050,
  "fairy tail 2": 3002850,
  "marvel's spider-man remastered": 1817070,
  "marvel's spider-man miles morales": 1817190,
  "spider-man miles morales": 1817190,
  "spider-man": 1817070,
  "elden ring": 1245620,
  "sekiro": 814380,
  "dark souls iii": 374320,
  "dark souls remastered": 570940,
  "dark souls ii": 335300,
  "cyberpunk 2077": 1091500,
  "hollow knight": 367520,
  "stardew valley": 413150,
  "the witcher 3": 292030,
  "skyrim special edition": 489830,
  "fallout 4": 377160,
  "palworld": 1623730,
  "lies of p": 1627720,
  "celeste": 504230,
  "slay the spire": 646570,
  "gtav": 271590,
  "gta v": 271590,
  "gta 5": 271590,
  "rdr2": 1174180,
  "rdr 2": 1174180,
  "bg3": 1086940,
  "cp2077": 1091500,
  "er": 1245620,
  "ddlc": 1388880,
  "ddlc plus": 1388880,
  "re2": 883710,
  "re3": 952060,
  "re4": 2050650,
  "re7": 418370,
  "re8": 1196590,
  "p5r": 1687950,
  "p4g": 1113000,
  "p3r": 2161700,
};

/** Cache mémoire : chargé une seule fois depuis localStorage, mis à jour en mémoire et persisté en différé. */
let memCache: Record<string, number | null> | null = null;
let persistTimer: ReturnType<typeof setTimeout> | null = null;

function getCachedApps(): Record<string, number | null> {
  if (memCache) return memCache;
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    memCache = raw ? JSON.parse(raw) : {};
  } catch {
    memCache = {};
  }
  return memCache!;
}

function setCachedApp(name: string, appId: number | null) {
  const cache = getCachedApps();
  cache[name.toLowerCase().trim()] = appId;
  // Persiste en différé pour éviter les écritures localStorage répétées
  if (persistTimer) clearTimeout(persistTimer);
  persistTimer = setTimeout(() => {
    try { localStorage.setItem(CACHE_KEY, JSON.stringify(cache)); } catch { /* stockage indisponible */ }
    persistTimer = null;
  }, 2000);
}

/** Jaquette haute définition widescreen 16:9 (616x353). */
export function getSteamCapsuleUrl(appId: number): string {
  return `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/${appId}/capsule_616x353.jpg`;
}

/** Bannière standard Steam (460x215) utilisée en repli. */
export function getSteamHeaderUrl(appId: number): string {
  return `https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/${appId}/header.jpg`;
}

function cleanGameName(raw: string): string {
  return raw
    .replace(/\s*\([^)]*\)/g, "") // retire "(Documents)", "(AppData)"...
    .replace(/[_+]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

function findAliasAppId(name: string): number | null {
  const norm = cleanGameName(name).toLowerCase();
  if (COMMON_ALIASES[norm]) return COMMON_ALIASES[norm];

  const alphanumericOnly = norm.replace(/[^a-z0-9]/g, "");
  for (const [k, v] of Object.entries(COMMON_ALIASES)) {
    if (k.replace(/[^a-z0-9]/g, "") === alphanumericOnly) {
      return v;
    }
  }
  return null;
}

/** File d'attente : max 3 recherches Steam simultanées + déduplication des recherches en cours. */
const pendingSearches = new Map<string, Promise<number | null>>();
let activeSearches = 0;
const MAX_CONCURRENT = 3;
const searchQueue: Array<() => void> = [];

function runNextSearch() {
  if (searchQueue.length > 0 && activeSearches < MAX_CONCURRENT) {
    activeSearches++;
    const next = searchQueue.shift()!;
    next();
  }
}

/** Recherche Steam multi-sources : Store Search officiel puis recherche communautaire floue. */
async function searchSteamAppIdRaw(cleanName: string): Promise<number | null> {
  // 1. Recherche officielle Steam Store API
  try {
    const res = await fetch(`https://store.steampowered.com/api/storesearch/?term=${encodeURIComponent(cleanName)}&l=english&cc=US`);
    if (res.ok) {
      const data: { total?: number; items?: Array<{ id: number }> } = await res.json();
      if (data && data.total && data.items && data.items.length > 0) {
        return data.items[0].id;
      }
    }
  } catch {
    // Continue vers le repli
  }

  // 2. Recherche tolérante Steam Community SearchApps
  try {
    const res = await fetch(`https://steamcommunity.com/actions/SearchApps/${encodeURIComponent(cleanName)}`);
    if (res.ok) {
      const items: Array<{ appid: string }> = await res.json();
      if (Array.isArray(items) && items.length > 0 && items[0].appid) {
        const id = parseInt(items[0].appid, 10);
        if (Number.isFinite(id) && id > 0) return id;
      }
    }
  } catch {
    // Continue vers le repli sur mot principal
  }

  // 3. Repli sur le premier mot significatif (ex: "Bramble TMK" -> "Bramble")
  const firstWord = cleanName.split(/\s+/)[0];
  if (firstWord && firstWord.length > 3 && firstWord.toLowerCase() !== cleanName.toLowerCase()) {
    try {
      const res = await fetch(`https://steamcommunity.com/actions/SearchApps/${encodeURIComponent(firstWord)}`);
      if (res.ok) {
        const items: Array<{ appid: string }> = await res.json();
        if (Array.isArray(items) && items.length > 0 && items[0].appid) {
          const id = parseInt(items[0].appid, 10);
          if (Number.isFinite(id) && id > 0) return id;
        }
      }
    } catch {
      // Échec complet
    }
  }

  return null;
}

function searchSteamAppId(cleanName: string): Promise<number | null> {
  const key = cleanName.toLowerCase();
  const existing = pendingSearches.get(key);
  if (existing) return existing;

  const promise = new Promise<number | null>((resolve) => {
    const execute = () => {
      searchSteamAppIdRaw(cleanName).then(resolve).catch(() => resolve(null)).finally(() => {
        activeSearches--;
        pendingSearches.delete(key);
        runNextSearch();
      });
    };
    if (activeSearches < MAX_CONCURRENT) {
      activeSearches++;
      execute();
    } else {
      searchQueue.push(execute);
    }
  });
  pendingSearches.set(key, promise);
  return promise;
}

export function useSteamCoverUrls(gameName: string, steamAppId?: number | null) {
  const [urls, setUrls] = useState<{ coverUrl: string | null; fallbackUrl: string | null }>(() => {
    const id = steamAppId || findAliasAppId(gameName);
    if (id) {
      return { coverUrl: getSteamCapsuleUrl(id), fallbackUrl: getSteamHeaderUrl(id) };
    }
    const cached = getCachedApps()[gameName.toLowerCase().trim()];
    if (typeof cached === "number") {
      return { coverUrl: getSteamCapsuleUrl(cached), fallbackUrl: getSteamHeaderUrl(cached) };
    }
    return { coverUrl: null, fallbackUrl: null };
  });

  useEffect(() => {
    const key = gameName.toLowerCase().trim();
    const directId = steamAppId || findAliasAppId(gameName);
    if (directId) {
      setCachedApp(key, directId);
      setUrls({ coverUrl: getSteamCapsuleUrl(directId), fallbackUrl: getSteamHeaderUrl(directId) });
      return;
    }
    const cached = getCachedApps();
    if (typeof cached[key] === "number") {
      const id = cached[key]!;
      setUrls({ coverUrl: getSteamCapsuleUrl(id), fallbackUrl: getSteamHeaderUrl(id) });
      return;
    }

    let active = true;
    const cleanName = cleanGameName(gameName);

    searchSteamAppId(cleanName)
      .then((id) => {
        if (!active) return;
        setCachedApp(key, id);
        if (id) {
          setUrls({ coverUrl: getSteamCapsuleUrl(id), fallbackUrl: getSteamHeaderUrl(id) });
        } else {
          setUrls({ coverUrl: null, fallbackUrl: null });
        }
      })
      .catch(() => {
        if (!active) return;
        setUrls({ coverUrl: null, fallbackUrl: null });
      });

    return () => {
      active = false;
    };
  }, [gameName, steamAppId]);

  return urls;
}

export function useSteamCover(gameName: string, steamAppId?: number | null) {
  const { coverUrl } = useSteamCoverUrls(gameName, steamAppId);
  return coverUrl;
}
