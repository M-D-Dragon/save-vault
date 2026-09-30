# SaveVault — Save Manager & Editor (Tauri 2 + React)

> **Agents / contributeurs : lisez `AGENTS.md`** (règles de sécurité des sauvegardes, détection, traductions, thème).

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
| `src-tauri/src/games.rs` | Détection : base `known_games.json`, dossiers perso, heuristique (Documents, My Games, Saved Games, LocalLow, AppData). Tests intégrés |
| `src-tauri/src/backup.rs` | Backup zip, restauration, import (zip / dossier / fichier). Échange par renommage, backup auto avant remplacement, protection zip-slip |
| `src-tauri/src/codec.rs` | Détection/retrait des couches gzip, zlib, base64, LZString (RPG Maker) et ré-encodage à l'identique |
| `src-tauri/src/editor.rs` | Détection JSON / INI / binaire, champs plats, réécriture ciblée, comparaison avec un backup, `.savevault.bak` + écriture atomique |
| `src-tauri/src/binary.rs` | Scanner de valeurs binaires (i32 / i64 / f32 / f64) : scan, affinage, écriture |
| `src-tauri/src/lib.rs` | Commandes Tauri (`spawn_blocking`) |
| `src/lib/api.ts` | Types + appels `invoke` |
| `src/pages/*` | Dashboard, Mes Jeux, Éditeur, Paramètres |
| `src/lib/i18n.tsx` | Traductions FR / EN / ES, pluriels, formatage des tailles et dates selon la langue |
| `src/lib/theme.tsx` | Thème : mode système / sombre / clair + 6 couleurs d'accent (variables CSS) |

## Langue et thème
Réglables dans **Paramètres → Apparence**, et rapidement depuis le bas de la barre latérale (langue + bascule clair/sombre). Les choix sont mémorisés.

- **Ajouter une langue** : dans `src/lib/i18n.tsx`, ajouter son code à `Lang`, à `LANGUAGES` et à `LOCALES`, puis un dictionnaire complet (typé `Dict` : le compilateur signale toute clé manquante). Pluriels : `clé.one` / `clé.other`.
- **Ajouter une couleur d'accent** : une entrée dans `PALETTES` (`src/lib/theme.tsx`) + son nom `settings.accent.<id>` dans chaque dictionnaire.
- **Écrire de nouveaux écrans** : pas de couleurs en dur (`text-zinc-*`, `bg-white/…`). Utiliser les jetons Tailwind `text-fg`, `text-fg-muted`, `border-ink/10`, `bg-well`, `bg-accent`, `text-accent-soft`… ils suivent automatiquement le mode et l'accent.

## Détection des jeux
Les jeux sont cherchés dans **Documents** (y compris les dossiers d'éditeurs comme `KoeiTecmo\<Jeu>\SAVEDATA` et les dossiers par identifiant Steam comme `Marvel's Spider-Man Remastered\<steamid>`), Documents publics, My Games, Saved Games, LocalLow et AppData (mode strict). Détails et règles : voir `AGENTS.md` §6. Un jeu introuvable s'ajoute avec **Ajouter un dossier**.

## Ajouter un jeu connu
Ajoutez une entrée dans `src-tauri/known_games.json` avec les jetons
`{Documents}`, `{PublicDocuments}`, `{AppData}`, `{LocalAppData}`, `{LocalLow}`, `{SavedGames}`, `{Home}`.
Le premier chemin existant gagne ; `*` remplace un sous-dossier quelconque (identifiant Steam) ; `"each": true` traite chaque sous-dossier comme un jeu (dossier d'éditeur).

## Tests
`cd src-tauri && cargo test` : la détection est testée sur de faux profils utilisateur (Spider-Man, KoeiTecmo, faux positifs Office/Firefox…).

## Ajouter un format d'éditeur (TOML, XML…)
Dans `editor.rs` : une fonction de lecture → `SaveDocument`, une d'écriture → `Vec<u8>`, et une ligne dans `format_of`.

## Éditeur : comment identifier une valeur
- **Fichier lisible (JSON/INI)** : cherchez par nom *ou par valeur* (ex. votre montant d'or). Onglet *Changements* : « Instantané », jouez, sauvegardez en jeu, « Recharger » → seules les valeurs qui ont bougé s'affichent. Vous pouvez aussi comparer avec n'importe quel backup.
- **Fichier binaire** : onglet *Scanner de valeurs*. Cherchez la valeur vue en jeu, changez-la en jeu, sauvegardez, « Recharger », puis « Affiner » avec la nouvelle valeur.
- **Enregistrer sous…** écrit une copie sans toucher à l'original.

## Limites connues
- Les messages d'erreur renvoyés par le backend Rust (`src-tauri/src/*.rs`) sont encore en français, quelle que soit la langue choisie. Les traduire demanderait de renvoyer des codes d'erreur plutôt que du texte.
- Les fichiers chiffrés ou dans un format propriétaire (ex. .sl2 de FromSoftware) ne sont pas éditables ; ils restent sauvegardables/restaurables.
- XML, SQLite, pickle (Ren'Py) et Unity PlayerPrefs ne sont pas encore décodés : ils s'ouvrent dans le scanner binaire.
- L'écriture INI ne conserve pas les commentaires.
