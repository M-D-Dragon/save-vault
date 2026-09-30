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
  "attack on titan 2": 630050,
  "attack on titan2 aot2": 630050,
  "attack on titan 2 - a.o.t.2": 630050,
  "fairy tail 2": 2479810,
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
};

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
    const directId = steamAppId || findAliasAppId(gameName);
    if (directId) {
      setUrls({ coverUrl: getSteamCapsuleUrl(directId), fallbackUrl: getSteamHeaderUrl(directId) });
      return;
    }

    const key = gameName.toLowerCase().trim();
    const cached = getCachedApps();
    if (typeof cached[key] === "number") {
      const id = cached[key]!;
      setUrls({ coverUrl: getSteamCapsuleUrl(id), fallbackUrl: getSteamHeaderUrl(id) });
      return;
    }

    let active = true;
    const cleanName = cleanGameName(gameName);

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
          setUrls({ coverUrl: getSteamCapsuleUrl(matched.id), fallbackUrl: getSteamHeaderUrl(matched.id) });
        } else {
          // Essayer avec le premier mot principal si le nom a plusieurs mots (ex: "Bramble TMK" -> "Bramble")
          const firstWord = cleanName.split(/\s+/)[0];
          if (firstWord && firstWord.length > 3 && firstWord !== cleanName) {
            fetch(`https://store.steampowered.com/api/storesearch/?term=${encodeURIComponent(firstWord)}&l=english&cc=US`)
              .then((r) => r.json())
              .then((subData: { total?: number; items?: Array<{ id: number; name: string }> }) => {
                if (!active) return;
                if (subData && subData.total && subData.items && subData.items.length > 0) {
                  const subMatch = subData.items[0];
                  setCachedApp(key, subMatch.id);
                  setUrls({ coverUrl: getSteamCapsuleUrl(subMatch.id), fallbackUrl: getSteamHeaderUrl(subMatch.id) });
                } else {
                  setCachedApp(key, null);
                  setUrls({ coverUrl: null, fallbackUrl: null });
                }
              })
              .catch(() => {
                if (!active) return;
                setUrls({ coverUrl: null, fallbackUrl: null });
              });
          } else {
            setCachedApp(key, null);
            setUrls({ coverUrl: null, fallbackUrl: null });
          }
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
