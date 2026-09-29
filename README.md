# SaveVault — Save Manager & Editor (Tauri 2 + React)

## Prérequis
- Node 18+ et Rust stable (https://rustup.rs)
- Windows : WebView2 (inclus dans Windows 11) et Build Tools C++ ; Linux : `libwebkit2gtk-4.1-dev` et dépendances Tauri

## Lancer
```bash
npm install
npm run tauri dev      # application complète
npm run dev            # interface seule dans le navigateur (données de démonstration)
npm run tauri build    # installeur
```

## Architecture
| Fichier | Rôle |
|---|---|
| `src-tauri/src/games.rs` | Scan : base `known_games.json`, heuristique (My Games, Saved Games, LocalLow), dossiers perso |
| `src-tauri/src/backup.rs` | Backup zip, restauration, import (zip / dossier / fichier). Échange par renommage, backup auto avant remplacement, protection zip-slip |
| `src-tauri/src/editor.rs` | Lecture JSON/INI en champs plats, réécriture ciblée, `.savevault.bak` + écriture atomique |
| `src-tauri/src/lib.rs` | Commandes Tauri (`spawn_blocking`) |
| `src/lib/api.ts` | Types + appels `invoke` |
| `src/pages/*` | Dashboard, Mes Jeux, Éditeur, Paramètres |

## Ajouter un jeu connu
Ajoutez une entrée dans `src-tauri/known_games.json` avec les jetons
`{Documents}`, `{AppData}`, `{LocalAppData}`, `{LocalLow}`, `{SavedGames}`, `{Home}`.

## Ajouter un format d'éditeur (TOML, XML…)
Dans `editor.rs` : une fonction de lecture → `SaveDocument`, une d'écriture → `Vec<u8>`, et une ligne dans `format_of`.

## Limites connues
- Les fichiers binaires (.sav, .sl2…) sont sauvegardés/restaurés mais pas éditables.
- L'écriture INI ne conserve pas les commentaires.
