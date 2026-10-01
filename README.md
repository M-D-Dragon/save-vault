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
| `src-tauri/src/games.rs` | Scan : base `known_games.json`, dossiers perso, heuristique (Documents, dossiers d'éditeurs comme KoeiTecmo, Saved Games, LocalLow, AppData) |
| `src-tauri/src/backup.rs` | Backup zip, restauration, import (zip / dossier / fichier), suppression d'une sauvegarde complète. Échange par renommage, backup auto avant remplacement/suppression, protection zip-slip |
| `src-tauri/src/codec.rs` | Détection/retrait des couches gzip, zlib, base64, LZString (RPG Maker) et ré-encodage à l'identique |
| `src-tauri/src/editor.rs` | Détection JSON / INI / GVAS / binaire, champs plats, réécriture ciblée, comparaison avec un backup, `.savevault.bak` + écriture atomique |
| `src-tauri/src/gvas.rs` | Analyseur et modificateur de sauvegardes Unreal Engine UE4/UE5 (GVAS / .sav, Palworld) : structs, tableaux, maps, chaînes redimensionnables |
| `src-tauri/src/binary.rs` | Scanner de valeurs binaires (i32 / i64 / f32 / f64) et inspecteur hexadécimal |
| `src-tauri/src/lib.rs` | Commandes Tauri (`spawn_blocking`) |
| `src/lib/api.ts` | Types + appels `invoke` |
| `src/pages/*` | Dashboard, Mes Jeux, Éditeur, Paramètres |
| `src/lib/i18n.tsx` | Traductions FR / EN / ES, pluriels, formatage des tailles et dates selon la langue |
| `src/lib/theme.tsx` | Thème : mode système / sombre / clair + 6 couleurs d'accent (variables CSS) |

## Règles du projet
Toutes les règles (détection, sécurité des données, interface, traductions, checklist) sont dans **[AGENTS.md](AGENTS.md)** : à lire avant de modifier le code.

## Supprimer une sauvegarde
Sur la carte d'un jeu, l'icône corbeille supprime le dossier de sauvegarde complet. Un backup « avant suppression » est créé d'abord (case cochée par défaut) : le jeu reste alors visible, grisé, et le backup se restaure depuis l'historique. « Tout supprimer » dans l'historique efface les backups d'un jeu.

## Langue et thème
Réglables dans **Paramètres → Apparence**, et rapidement depuis le bas de la barre latérale (langue + bascule clair/sombre). Les choix sont mémorisés.

- **Ajouter une langue** : dans `src/lib/i18n.tsx`, ajouter son code à `Lang`, à `LANGUAGES` et à `LOCALES`, puis un dictionnaire complet (typé `Dict` : le compilateur signale toute clé manquante). Pluriels : `clé.one` / `clé.other`.
- **Ajouter une couleur d'accent** : une entrée dans `PALETTES` (`src/lib/theme.tsx`) + son nom `settings.accent.<id>` dans chaque dictionnaire.
- **Écrire de nouveaux écrans** : pas de couleurs en dur (`text-zinc-*`, `bg-white/…`). Utiliser les jetons Tailwind `text-fg`, `text-fg-muted`, `border-ink/10`, `bg-well`, `bg-accent`, `text-accent-soft`… ils suivent automatiquement le mode et l'accent.

## Ajouter un jeu connu
Ajoutez une entrée dans `src-tauri/known_games.json` avec les jetons
`{Documents}`, `{AppData}`, `{LocalAppData}`, `{LocalLow}`, `{SavedGames}`, `{Home}` (un segment `*` = n'importe quel sous-dossier). La plupart des jeux sont de toute façon détectés automatiquement, y compris ceux rangés dans `Documents` (ex. `Documents\KoeiTecmo\FAIRY TAIL 2`, ou un dossier d'ID Steam).

## Ajouter un format d'éditeur (TOML, XML…)
Dans `editor.rs` : une variante de `Parsed` (détectée par `parse()`), sa lecture dans `fields_of()` / `read_save_file()` et son écriture.

## Éditeur : fonctionnalités et astuces
- **Jaquettes officielles & accès direct** : les cartes affichent la jaquette Steam du jeu et un bouton directement sur la jaquette pour ouvrir le dossier de sauvegarde dans l'explorateur Windows.
- **Unreal Engine GVAS (`.sav`)** : UE4 et UE5, y compris **Palworld** (`PlZ` zlib simple/double et `PlM` Oodle des versions récentes ; un `PlM` est réécrit en `PlZ`). Le fichier est lu en entier (structs, tableaux, maps, sets, vecteurs) et chaque valeur scalaire est éditable avec son chemin complet (`Inventaire › [3] › Quantité`). Les chaînes peuvent changer de longueur : les tailles des conteneurs englobants sont corrigées. Un passage qu'on ne sait pas lire est laissé intact et signalé (« lecture partielle »).
- **Unity & .NET BinaryFormatter (`NRBF`)** : lecture complète du flux (classes, objets imbriqués, tableaux, listes, références, `ClassWithId`) : deux objets de même classe ont chacun leurs champs (`items › [1] › count`). Préfixes Unity `Binary` / `||` + Base64 gérés. Les chaînes peuvent changer de longueur.
- **Flash Local SharedObject (`.sol`)** : détection et décodage AMF0 des variables scalaires (nombres f64, booléens, chaînes) avec modification directe.
- **Ren'Py (`.save` / ZIP / Python Pickle)** : détection automatique des archives Ren'Py et flux pickle, décompilation sans risque du bytecode PVM, extraction de toutes les variables du `store` (affection, statistiques, points, flags, chaînes), et ré-encodage transparent à la sauvegarde.
- **RPG Maker (`.rpgsave`, `.rmmzsave`)** : décodage automatique des couches LZString et JSON, ré-encodage transparent à la sauvegarde, et inspecteur dédié avec onglets Équipe & Or, Héros (PV, PM, Niveau 99), Objets & Équipements (Tous x99), Variables et Interrupteurs.
- **Actions rapides & Boosters par domaine (inspiré de paradoxie/saveeditor)** : classement intelligent des champs de n'importe quelle sauvegarde en 5 domaines clés (💰 Argent & Or, ⭐ Niveau & XP, ⚔️ Stats & Combat, 🎒 Objets & Stock, 🚩 Flags & Progrès) avec boutons boosters rapides (+10k, +100k, Max, x2, x99, Tout débloquer) et ajustements pas-à-pas `[-]` / `[+]`.
- **Assistant Comparateur Diff Avant / Après** : isolez en 1 seconde la variable exacte d'une ressource ou stat en comparant deux sauvegardes avant et après une action de jeu (dépense, combat, quête). Compatible entre slots, backups ou fichiers sur disque, avec injection directe dans l'éditeur.
- **« Coller un code » (inspiré de SaveEditOnline)** : collez directement un code de sauvegarde ou une chaîne exportée (Base64, LZString RPG Maker, JSON, chaînes URL-encodées, Unity Binary), éditez toutes les variables, puis copiez le code ré-encodé dans le presse-papiers ou téléchargez-le.
- **Actions groupées** : barre d'actions groupées pour appliquer instantanément une valeur ou un modificateur (+1k, +10k, x2, Max, Tous Vrai/Faux) à toutes les variables filtrées.
- **Fichier lisible (JSON / INI / GVAS / NRBF / SOL / Ren'Py)** :
  - *Onglet Actions rapides* : vue catégorisée par domaine de jeu avec boosters et contrôles directs.
  - *Onglet RPG Maker* : inspecteur spécialisé pour les héros, l'or, les objets et les interrupteurs.
  - *Onglet Champs* : filtres par type avec compteurs, recherche par nom ou valeur exacte, et actions clés.
  - *Onglet Code / Texte brut* : éditeur complet avec numéros de lignes, validation JSON en direct et bouton « Formater le JSON ».
  - *Onglet Changements* : « Instantané » avant de jouer pour isoler ce qui change en jeu, ou comparaison avec n'importe quel backup.
- **Fichier binaire** :
  - *Scanner de valeurs* : recherche et affinage successif (i32, i64, f32, f64).
  - *Inspecteur hexadécimal* : visualisation paginée des octets, adresses et décodeur ASCII.
- **Enregistrer sous…** écrit une copie sans toucher à l'original.

## Limites connues
- Les messages d'erreur renvoyés par le backend Rust (`src-tauri/src/*.rs`) sont encore en français, quelle que soit la langue choisie. Les traduire demanderait de renvoyer des codes d'erreur plutôt que du texte.
- Les fichiers chiffrés ou dans un format propriétaire (ex. .sl2 de FromSoftware) ne sont pas éditables ; ils restent sauvegardables/restaurables.
- Les fichiers INI sont modifiés **ligne par ligne** : commentaires, ordre, espacement, guillemets (Godot, Unreal) et fins de ligne sont conservés ; une clé absente est ajoutée dans sa section.
- Les fichiers JSON sont réécrits avec leur présentation d'origine (tabulations / espaces, fins de ligne, saut de ligne final). Un entier reste un entier.
