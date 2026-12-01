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
  "upgun": 1575870,
  "troublemaker": 1498740,
  "rotatex": 1069270,
  "cube runner": 567280,
  "cuberunner": 567280,
  "tale of immortal": 1468810,
  "鬼谷八荒": 1468810,
  "guigubahuang": 1468810,
  "鬼谷八荒 tale of immortal": 1468810,
  "bloody spell": 992300,
  "bloodyspell": 992300,
  "嗜血印": 992300,
  "嗜血印 bloody spell": 992300,
  "shixue": 992300,
  "immortal life": 1201230,
  "wizardry variants daphne": 2379740,
  "adventure capitalist": 346900,
  "adventurecapitalist": 346900,
  "adcap": 346900,
  "gujian3": 994280,
  "gujian 3": 994280,
  "古剑奇谭三": 994280,
  "古剑奇谭三 (gujian3)": 994280,
  "古剑奇谭三(gujian3)": 994280,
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
  "napoleon: total war": 34030,
  "napoleon total war": 34030,
  "empire: total war": 10500,
  "empire total war": 10500,
  "ghostwire: tokyo": 1475810,
  "ghostwire tokyo": 1475810,
  "sifu": 2138710,
  "red dead redemption 2": 1174180,
  "lost castle": 434650,
  "fallout: new vegas": 22380,
  "fallout new vegas": 22380,
  "falloutnv": 22380,
  "fallout 3": 22300,
  "911 operator": 503560,
  "911 fr": 1089540,
};

const COVER_URL_CACHE_KEY = "savevault.cover_urls";
let coverUrlCache: Record<string, { coverUrl: string; fallbackUrl: string } | null> | null = null;
let coverUrlTimer: ReturnType<typeof setTimeout> | null = null;

function getCachedCoverUrls(): Record<string, { coverUrl: string; fallbackUrl: string } | null> {
  if (coverUrlCache) return coverUrlCache;
  try {
    const raw = localStorage.getItem(COVER_URL_CACHE_KEY);
    coverUrlCache = raw ? JSON.parse(raw) : {};
  } catch {
    coverUrlCache = {};
  }
  return coverUrlCache!;
}

function setCachedCoverUrl(name: string, urls: { coverUrl: string; fallbackUrl: string } | null) {
  const cache = getCachedCoverUrls();
  cache[name.toLowerCase().trim()] = urls;
  if (coverUrlTimer) clearTimeout(coverUrlTimer);
  coverUrlTimer = setTimeout(() => {
    try { localStorage.setItem(COVER_URL_CACHE_KEY, JSON.stringify(cache)); } catch {}
    coverUrlTimer = null;
  }, 2000);
}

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

/** Bannière standard Steam (460x215) utilisée en repli sur un CDN alternatif. */
export function getSteamHeaderUrl(appId: number): string {
  return `https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/${appId}/header.jpg`;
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

function isLikelyRenPyOrGeneratedName(name: string): boolean {
  const norm = cleanGameName(name).toLowerCase();
  if (/-\d{6,}/.test(norm)) return true;
  if (/^(?:rio_?test|test_?0|lose_\d|step-)/i.test(norm)) return true;
  return false;
}

function isStrictTitleMatch(query: string, resultTitle: string): boolean {
  const q = query.toLowerCase().replace(/[^a-z0-9]/g, "");
  const r = resultTitle.toLowerCase().replace(/[^a-z0-9]/g, "");
  if (!q || !r) return false;
  if (q === r) return true;
  if (q.includes(r) || r.includes(q)) {
    const ratio = Math.min(q.length, r.length) / Math.max(q.length, r.length);
    return ratio >= 0.8;
  }
  return false;
}

/** Recherche Steam multi-sources : Store Search officiel puis recherche communautaire avec vérification stricte. */
async function searchSteamAppIdRaw(cleanName: string): Promise<number | null> {
  if (isLikelyRenPyOrGeneratedName(cleanName)) {
    return null;
  }

  // 1. Recherche officielle Steam Store API
  try {
    const res = await fetch(`https://store.steampowered.com/api/storesearch/?term=${encodeURIComponent(cleanName)}&l=english&cc=US`);
    if (res.ok) {
      const data: { total?: number; items?: Array<{ id: number; name?: string }> } = await res.json();
      if (data && data.total && data.items && data.items.length > 0) {
        const top = data.items[0];
        if (top && top.name && isStrictTitleMatch(cleanName, top.name)) {
          return top.id;
        }
      }
    }
  } catch {
    // Continue vers le repli
  }

  // 2. Recherche Steam Community SearchApps
  try {
    const res = await fetch(`https://steamcommunity.com/actions/SearchApps/${encodeURIComponent(cleanName)}`);
    if (res.ok) {
      const items: Array<{ appid: string; name?: string }> = await res.json();
      if (Array.isArray(items) && items.length > 0 && items[0].appid) {
        const top = items[0];
        if (top.name && isStrictTitleMatch(cleanName, top.name)) {
          const id = parseInt(top.appid, 10);
          if (Number.isFinite(id) && id > 0) return id;
        }
      }
    }
  } catch {
    // Échec complet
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

/** Jaquettes personnalisées pour les jeux non-Steam ou delistés (ex: Spider-Man: Web of Shadows). */
const CUSTOM_COVERS: Record<string, { coverUrl: string; fallbackUrl?: string }> = {
  "spider-man: web of shadows": {
    coverUrl: "/covers/spiderman-web-of-shadows.jpg",
    fallbackUrl: "https://upload.wikimedia.org/wikipedia/en/4/48/Web_of_shadows_boxart.jpg",
  },
  "spider-man web of shadows": {
    coverUrl: "/covers/spiderman-web-of-shadows.jpg",
    fallbackUrl: "https://upload.wikimedia.org/wikipedia/en/4/48/Web_of_shadows_boxart.jpg",
  },
  "spiderman web of shadows": {
    coverUrl: "/covers/spiderman-web-of-shadows.jpg",
    fallbackUrl: "https://upload.wikimedia.org/wikipedia/en/4/48/Web_of_shadows_boxart.jpg",
  },
};

function findCustomCover(gameName: string): { coverUrl: string; fallbackUrl: string | null } | null {
  const norm = cleanGameName(gameName).toLowerCase();
  if (CUSTOM_COVERS[norm]) {
    const c = CUSTOM_COVERS[norm];
    return { coverUrl: c.coverUrl, fallbackUrl: c.fallbackUrl || c.coverUrl };
  }
  const alphanumericOnly = norm.replace(/[^a-z0-9]/g, "");
  for (const [k, v] of Object.entries(CUSTOM_COVERS)) {
    if (k.replace(/[^a-z0-9]/g, "") === alphanumericOnly) {
      return { coverUrl: v.coverUrl, fallbackUrl: v.fallbackUrl || v.coverUrl };
    }
  }
  return null;
}

function isSteamCoversEnabled(): boolean {
  try {
    const raw = JSON.parse(localStorage.getItem("savevault.settings") ?? "{}") as { steamCoversEnabled?: boolean };
    return raw.steamCoversEnabled !== false;
  } catch {
    return true;
  }
}

/** Recherche Epic Games Database (api.egdata.app) sans clé API. */
const pendingEgdata = new Map<string, Promise<{ coverUrl: string; fallbackUrl: string } | null>>();

async function searchEgdataCoverRaw(cleanName: string): Promise<{ coverUrl: string; fallbackUrl: string } | null> {
  if (!cleanName || cleanName.length < 2 || isLikelyRenPyOrGeneratedName(cleanName)) {
    return null;
  }
  try {
    const res = await fetch("https://api.egdata.app/search/v2/search?country=US&locale=en-US", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ title: cleanName, limit: 5 }),
    });
    if (!res.ok) return null;
    const data: {
      offers?: Array<{
        title?: string;
        keyImages?: Array<{ type?: string; url?: string }>;
      }>;
    } = await res.json();
    const offers = data?.offers ?? [];
    if (offers.length === 0) return null;

    const best =
      offers.find((o) => o.title && isStrictTitleMatch(cleanName, o.title) && (o.keyImages?.length ?? 0) > 0) ??
      offers.find((o) => o.title && o.title.toLowerCase().includes(cleanName.toLowerCase()) && (o.keyImages?.length ?? 0) > 0) ??
      offers.find((o) => (o.keyImages?.length ?? 0) > 0);
    const imgs = (best?.keyImages ?? []).filter((k) => typeof k.url === "string" && /^https?:\/\//i.test(k.url));
    if (imgs.length === 0) return null;

    const priority = ["DieselStoreFrontWide", "OfferImageWide", "Featured", "DieselGameBox", "Thumbnail", "OfferImageTall"];
    imgs.sort((a, b) => {
      const ia = priority.indexOf(a.type ?? "");
      const ib = priority.indexOf(b.type ?? "");
      return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
    });
    const coverUrl = imgs[0].url!;
    const fallbackUrl = imgs[1]?.url ?? coverUrl;
    return { coverUrl, fallbackUrl };
  } catch {
    return null;
  }
}

function searchEgdataCover(cleanName: string): Promise<{ coverUrl: string; fallbackUrl: string } | null> {
  const key = cleanName.toLowerCase();
  const existing = pendingEgdata.get(key);
  if (existing) return existing;
  const p = searchEgdataCoverRaw(cleanName).finally(() => pendingEgdata.delete(key));
  pendingEgdata.set(key, p);
  return p;
}

export function clearSteamCoverCache(): void {
  memCache = {};
  coverUrlCache = {};
  try {
    localStorage.removeItem(CACHE_KEY);
    localStorage.removeItem(COVER_URL_CACHE_KEY);
  } catch {}
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent("savevault:steam-covers"));
  }
}

export function useSteamCoverUrls(gameName: string, steamAppId?: number | null, engine?: string) {
  const isRenPy = engine === "renpy" || isLikelyRenPyOrGeneratedName(gameName);
  const [coversEnabled, setCoversEnabled] = useState<boolean>(isSteamCoversEnabled);

  useEffect(() => {
    const onToggle = () => setCoversEnabled(isSteamCoversEnabled());
    window.addEventListener("savevault:steam-covers", onToggle);
    return () => window.removeEventListener("savevault:steam-covers", onToggle);
  }, []);

  const [urls, setUrls] = useState<{ coverUrl: string | null; fallbackUrl: string | null }>(() => {
    if (!isSteamCoversEnabled()) return { coverUrl: null, fallbackUrl: null };
    const custom = findCustomCover(gameName);
    if (custom) return custom;
    const id = steamAppId || findAliasAppId(gameName);
    if (id) {
      return { coverUrl: getSteamCapsuleUrl(id), fallbackUrl: getSteamHeaderUrl(id) };
    }
    if (isRenPy) {
      return { coverUrl: null, fallbackUrl: null };
    }
    const key = gameName.toLowerCase().trim();
    const cached = getCachedApps()[key];
    if (typeof cached === "number") {
      return { coverUrl: getSteamCapsuleUrl(cached), fallbackUrl: getSteamHeaderUrl(cached) };
    }
    const cachedCover = getCachedCoverUrls()[key];
    if (cachedCover) return cachedCover;
    return { coverUrl: null, fallbackUrl: null };
  });

  useEffect(() => {
    if (!coversEnabled) {
      setUrls({ coverUrl: null, fallbackUrl: null });
      return;
    }
    const custom = findCustomCover(gameName);
    if (custom) {
      setUrls(custom);
      return;
    }
    const key = gameName.toLowerCase().trim();
    const directId = steamAppId || findAliasAppId(gameName);
    if (directId) {
      setCachedApp(key, directId);
      setUrls({ coverUrl: getSteamCapsuleUrl(directId), fallbackUrl: getSteamHeaderUrl(directId) });
      return;
    }

    if (isRenPy) {
      setUrls({ coverUrl: null, fallbackUrl: null });
      return;
    }

    const cached = getCachedApps();
    if (typeof cached[key] === "number") {
      const id = cached[key]!;
      setUrls({ coverUrl: getSteamCapsuleUrl(id), fallbackUrl: getSteamHeaderUrl(id) });
      return;
    }

    const cachedCover = getCachedCoverUrls()[key];
    if (cachedCover) {
      setUrls(cachedCover);
      return;
    }

    let active = true;
    const cleanName = cleanGameName(gameName);

    searchSteamAppId(cleanName)
      .then(async (id) => {
        if (!active) return;
        setCachedApp(key, id);
        if (id) {
          setUrls({ coverUrl: getSteamCapsuleUrl(id), fallbackUrl: getSteamHeaderUrl(id) });
          return;
        }
        const eg = await searchEgdataCover(cleanName);
        if (!active) return;
        setCachedCoverUrl(key, eg);
        if (eg) {
          setUrls(eg);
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
  }, [gameName, steamAppId, isRenPy, coversEnabled]);

  return urls;
}

export function useSteamCover(gameName: string, steamAppId?: number | null, engine?: string) {
  const { coverUrl } = useSteamCoverUrls(gameName, steamAppId, engine);
  return coverUrl;
}
