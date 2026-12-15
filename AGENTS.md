# AGENTS.md — Règles du projet SaveVault

Fiche à lire **en entier avant de toucher au code**. Elle décrit ce qu'est le projet, comment il est organisé et surtout les règles à respecter. En cas de doute entre « aller vite » et « respecter une règle » : on respecte la règle.

---

## 1. Le projet en 30 secondes

**SaveVault** est une application de bureau (Windows en priorité) qui :

1. **détecte** les sauvegardes des jeux PC installés ;
2. les **sauvegarde** (backups zip), les **restaure** et en **importe** ;
3. les **édite** (JSON / INI / binaire) ;
4. permet de **supprimer une sauvegarde complète** (avec backup préalable).

Stack : **Tauri 2** (Rust) + **React 18** + **TypeScript** + **Tailwind 3** + **Vite**. Interface en **français / anglais / espagnol**, thème clair/sombre + 6 couleurs d'accent.

Le produit manipule des **fichiers de progression de joueurs**. Une erreur = des dizaines d'heures de jeu perdues. Toute la conception (section 6) part de là.

---

## 2. Commandes

```bash
npm install
npm run tauri dev        # application complète (Rust + interface)
npm run dev              # interface seule dans le navigateur, avec données de démonstration
npx tsc --noEmit         # vérification TypeScript (à lancer avant de conclure)
npm run build            # tsc + build Vite
cd src-tauri && cargo test    # tests Rust (détection, backups, suppression)
```

Prérequis : Node 18+, Rust stable récent. Sous Linux, les bibliothèques système de Tauri (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`…) sont nécessaires pour compiler.

**Avant de dire qu'une tâche est terminée**, il faut avoir lancé : `npx tsc --noEmit`, `npm run build` et, si du Rust a changé, `cargo test`. Ne jamais annoncer « ça marche » sans l'avoir vérifié.

---

## 3. Organisation du code

| Fichier | Rôle |
|---|---|
| `src-tauri/src/games.rs` | Détection des jeux : base connue, dossiers perso, heuristique (section 5) |
| `src-tauri/known_games.json` | Base des jeux connus (chemins avec jetons `{Documents}`, `{AppData}`…) |
| `src-tauri/src/backup.rs` | Backup zip, restauration, import, **suppression d'une sauvegarde**, fiche `game.json`, jeux « supprimés » |
| `src-tauri/src/codec.rs` | Couches gzip / zlib / base64 / LZString / `GameLayer` / Apollo, retirées et remises à l'identique |
| `src-tauri/src/crypto.rs` | Déchiffrement & cryptanalyse (AES-128/192/256 ECB/CBC/CTR/CFB, Unity ES3 PBKDF2, Unreal AES/Header, XOR, RC4) |
| `src-tauri/src/decoders/` | Suite complète de 173+ couches jeux, conteneurs, cartes consoles, `sumfind`, correctifs binaire (`fix_binary_checksums`) et fichiers compagnons (`companions`) |
| `src-tauri/src/apollo/` | Base embarquée de 2 400 patchs consoles PlayStation / PSP / PSV / PS4 (`patches.xz`) et moteur de re-signature |
| `src-tauri/use_engine/` | Moteur complet `universal-save-editor` (`TreeDoc`, `formats`, 444+ parseurs `fmt/`, `simple` 550+ `Spec`s + 117 TOML `data/games/`, catalogue de 679 jeux `games.rs`) |
| `src-tauri/src/oodle.rs` | Décompression / compression Oodle via DLL système ou `oozextract` en repli |
| `src-tauri/src/par.rs` | Parallélisation multi-cœur pour décompression/traitement de gros conteneurs |
| `src-tauri/src/renpy_sign.rs` | Re-signature ECDSA P-256 pour sauvegardes Ren'Py signées |
| `src-tauri/src/editor.rs` | Lecture/écriture JSON, INI, binaire, GVAS, NRBF, SOL ; comparaison avec un backup ; décodage/encodage de codes |
| `src-tauri/src/bethesda.rs` | Analyseur et éditeur sur place Fallout 1/2/3/NV/4 & Skyrim (`FO4_SAVEGAME`, `FO3SAVEGAME`, `TESV_SAVEGAME`, `SAVE.DAT`) |
| `src-tauri/src/bnd4.rs` | Analyseur et éditeur FromSoftware `BND4` (*Elden Ring*, *Dark Souls*, *Sekiro*, recalcul MD5 automatique) |
| `src-tauri/src/dat1.rs` | Analyseur et éditeur sur place Insomniac Games `1TAD` / `DAT1` (*Spider-Man*, *Miles Morales*, *Ratchet & Clank*) |
| `src-tauri/src/gtasa_de.rs` | Analyseur et éditeur sur place *GTA San Andreas Definitive Edition* (`GTASAsf*.sav`, `0x00ff00ff` + METADATA zlib) |
| `src-tauri/src/gvas.rs` | Analyseur et modificateur de sauvegardes Unreal Engine UE4/UE5 (GVAS / .sav, Palworld, blobs zlib imbriqués) |
| `src-tauri/src/msgpack.rs` | Analyseur et encodeur MessagePack (`.msgpack` / jeux indie et moteurs web/JSON binaires) |
| `src-tauri/src/nbt.rs` | Analyseur et encodeur NBT (*Minecraft* `level.dat`, `playerdata/*.dat`) |
| `src-tauri/src/northlight.rs` | Analyseur et éditeur Remedy Northlight `.chunk` (*Control*, *Alan Wake 2*, CRC32 recalculé) |
| `src-tauri/src/nrbf.rs` | Analyseur et modificateur de sauvegardes .NET BinaryFormatter (Unity, Yes Your Grace) |
| `src-tauri/src/redengine.rs` | Analyseur et éditeur CD Projekt REDengine (*The Witcher 3* `SNFHFZLC`/`NXZS` + LZ4, *Cyberpunk 2077* `CSAV`/`CZLF`) |
| `src-tauri/src/reengine.rs` | Déchiffreur Blowfish-LE, analyseur typé et re-signataire MurmurHash3_32 Capcom RE Engine (`DSSS`) |
| `src-tauri/src/renpy.rs` | Analyseur et modificateur de sauvegardes Ren'Py (.save zip / pickle Python PVM) |
| `src-tauri/src/sol.rs` | Analyseur et modificateur Flash Local SharedObject (.sol / AMF) |
| `src-tauri/src/binary.rs` | Scanner de valeurs binaires (`i32` / `i64` / `f32` / `f64`), inspecteur hexadécimal et diff binaire |
| `src-tauri/src/wgs.rs` | Parseur de conteneurs Xbox PC / Microsoft Store (`SystemAppData/wgs/container.*`) |
| `src-tauri/src/media.rs` | Indexation *in-place* (Steam, NVIDIA, Xbox Game Bar, dossiers perso) groupée par jeu pour Media Vault |
| `src-tauri/src/error.rs` | `AppError`, `Result`, helper `msg()` |
| `src-tauri/src/lib.rs` | Commandes Tauri (toutes via `spawn_blocking`) |
| `src/lib/api.ts` | Types + appels `invoke` + `convertFileSrc` (`mediaUrl`) + **mode démo** |
| `src/lib/steam.ts` | Récupération et mise en cache des jaquettes officielles Steam |
| `src/lib/store.tsx` | État global (jeux, page, favoris, trousseau crypto, dossiers média, réglages) |
| `src/lib/i18n.tsx` | Traductions FR / EN / ES, pluriels, formats |
| `src/lib/theme.tsx` | Thème clair/sombre + palettes d'accent (variables CSS) |
| `src/components/` | `GameCard`, `CommandPalette`, `BackupsDialog`, `ImportDialog`, `DeleteSaveDialog`, `Sidebar`, `editor/*`, `ui/*` |
| `src/pages/` | `Dashboard`, `Games`, `MediaVault`, `Backups`, `Editor`, `SettingsPage` |

---

## 4. Règles générales

- **Langue** : les commentaires et les messages d'erreur du backend sont en **français**. Le code (noms de variables, fonctions, types) est en anglais, sauf les noms de tests Rust qui peuvent être en français.
- **Commentaires** : ils expliquent le *pourquoi* (une contrainte, un piège), pas le *quoi*. Pas de commentaire qui répète le code.
- **Pas de dépendance ajoutée sans raison forte.** Réutiliser ce qui existe (`Dialog`, `Button`, `Switch`, `cn`, `errMsg`, `formatBytes`…) avant d'en créer un nouveau.
- **Changement minimal** : ne pas reformater ni réécrire des fichiers entiers pour une petite modification. Ne pas renommer/déplacer sans nécessité.
- **Pas de code mort** : `noUnusedLocals` / `noUnusedParameters` sont activés côté TypeScript ; côté Rust, aucun avertissement `cargo` ne doit rester.
- **Une fonctionnalité = code + traductions + tests + README/AGENTS.md** si elle change une règle ou l'architecture.

---

## 5. Détection des jeux (`games.rs`) — règles

### 5.1 Principe

Un dossier n'est **jamais compté deux fois**. Ordre de priorité :

1. **Jeux connus** (`known_games.json`) ;
2. **dossiers ajoutés à la main** (`source: "custom"`) ;
3. **heuristique** (`source: "heuristic"`) sur ces emplacements :

| Emplacement | Profondeur | Mode |
|---|---|---|
| `Documents` (y compris `My Games`) | 5 | normal + dossiers d'éditeurs |
| `Documents` publics | 5 | normal + dossiers d'éditeurs |
| `Saved Games` | 4 | « zone jeux » (`.dat` accepté) + éditeurs |
| `AppData\LocalLow` | 3 | « zone jeux » (`.dat` accepté) |
| `AppData\Roaming` et `AppData\Local` | 4 | **strict** (preuves fortes uniquement) |

### 5.2 Ce qui prouve qu'un dossier contient des sauvegardes (`dir_has_evidence`)

Analysé sur les fichiers **directement** dans le dossier :

- une extension de `SAVE_EXT` (`.sav`, `.save`, `.sl2`, `.es3`…) → preuve dans tous les modes ;
- `.dat` / `.profile` → seulement en « zone jeux » (Saved Games, LocalLow) ;
- un nom de fichier contenant `save` ou commençant par `slot` → hors mode strict ;
- un dossier nommé `Saves`, `SAVEDATA`, `SaveGames`… **ou** un ID de compte Steam (17 chiffres, `7656119…`) / Epic (32 hex) contenant de vrais fichiers (ni média, ni log, ni simple config).

Les fichiers de `NOT_SAVE_EXT` (images, logs, documents Office, code…) et `CONFIG_EXT` (`.ini`, `.cfg`) **ne comptent jamais** comme preuve.

### 5.3 Trouver le nom du jeu

On remonte depuis le dossier trouvé tant que le nom est **générique** (`SAVEDATA`, `Saves`, ID Steam, `slot1`, `Windows`, `Saved`…) jusqu'au premier nom « normal », sans jamais dépasser un conteneur (`My Games`, `Saved Games`, `Documents`, `AppData`…).

Exemples à garder fonctionnels (ils sont dans les tests) :

```
Documents\Marvel's Spider-Man Remastered\76561199859097845   → « Marvel's Spider-Man Remastered »
Documents\KoeiTecmo\Attack on Titan2_AOT2\SAVEDATA            → « Attack on Titan2 AOT2 »
Documents\KoeiTecmo\FAIRY TAIL 2                              → « FAIRY TAIL 2 » (dossier d'éditeur)
AppData\Local\MonJeu\Saved\SaveGames                          → « MonJeu »
```

- **Un seul** dossier de sauvegardes pour un jeu → on garde ce dossier tel quel.
- **Plusieurs** (deux comptes Steam, `Saves` + `Profiles`…) → on prend le dossier du jeu.

### 5.4 Dossiers d'éditeurs

Les sous-dossiers d'un éditeur listé dans `PUBLISHERS` (KoeiTecmo, Capcom, NBGI, Bandai Namco…) sont des jeux dès qu'ils contiennent un fichier utile, même sans extension reconnue. Cette règle ne vaut que pour Documents, Documents publics et Saved Games — **pas** AppData (trop de launchers et de caches).

### 5.5 Règles à ne pas enfreindre

- **Ne jamais suivre les liens symboliques** pendant le parcours (`file_type()`, pas `is_dir()` sur le chemin).
- **Toujours borner le parcours** (profondeur + budget de dossiers) : `Documents` contient les fichiers personnels de l'utilisateur.
- **Ignorer** les dossiers système, applications, caches et `*.savevault_tmp` / `*.savevault_old` / `*.savevault_del` (nos propres dossiers temporaires).
- **AppData reste strict.** Ne pas y accepter `.dat` ni les noms de fichiers contenant « save » : faux positifs garantis.
- **L'identifiant d'un jeu (`id`) est aussi le nom de son dossier de backups.** Ne jamais changer la façon de le calculer sans migration, sinon les anciens backups deviennent introuvables. Pour un dossier perso, l'`id` vient du nom **brut** du dossier (le nom affiché, lui, est « nettoyé »).
- Deux jeux de même nom : le second reçoit un suffixe de hash de son chemin dans l'`id`, et l'emplacement entre parenthèses dans le nom affiché.

### 5.6 Ajouter un jeu ou un éditeur

- **Jeu connu** : une entrée dans `known_games.json`. Jetons : `{Documents}`, `{AppData}` (Roaming), `{LocalAppData}`, `{LocalLow}`, `{SavedGames}`, `{Home}`. Un segment `*` correspond à n'importe quel sous-dossier. Le chemin doit pointer sur le dossier qui contient les sauvegardes. **N'ajouter que des chemins vérifiés** — jamais de chemin deviné.
- **Éditeur** : ajouter son nom (sans espaces ni casse) à `PUBLISHERS`.
- Toute évolution de la détection = **un test** dans `games.rs` (`#[cfg(test)]`), avec une arborescence temporaire qui reproduit le cas réel.

### 5.7 Détection du Launcher & Moteur de jeu (`games.rs`)

- **Launcher** : déterminé selon les indices réels dans le chemin, les fichiers, les manifestes locaux Steam/Epic et la bibliothèque Playnite (`detect_launcher_full`). **Attention** : `steamAppId` est **uniquement** un identifiant pour charger la jaquette Steam CDN — il ne doit **jamais** être utilisé pour déduire que le jeu provient de Steam :
  - `epic` : `EpicGames`, `Epic Games`, `com.epicgames`, `EOS`, composant de chemin ou sous-dossier avec identifiant de compte Epic 32 caractères hexadécimaux (ex. *Brotato* `1734772ce4c84636b87b1222309f937c`), correspondances dans les manifestes cloud d'Epic Games Launcher (`%LOCALAPPDATA%/EpicGamesLauncher/Saved/Saves`), manifestes locaux `%ProgramData%/Epic/EpicGamesLauncher/Data/Manifests/*.item`, ou source/plugin Epic dans Playnite (`games.db`) ;
  - `steam` : chemin sous `Steam/userdata` ou `steamapps`, identifiant de compte Steam 64 bits (17 chiffres `7656119...`), fichiers de synchronisation `.vdf` (`remotecache.vdf`, `steam_autocloud.vdf`), installation vérifiée localement dans `Steam/steamapps/libraryfolders.vdf` + `appmanifest_*.acf` ou `Steam/userdata/*/<appid>`, ou source/plugin Steam dans Playnite ;
  - `xbox` : `AppData/Local/Packages` avec `wgs`, `Xbox`, `SystemAppData`, `Microsoft.Xbox`, ou `C:\XboxGames` ;
  - `gog` : `GOG.com`, `Galaxy`, `goggame-*.info`, `goglog.ini`, ou source GOG dans Playnite ;
  - `amazon` : `Amazon Games` ou source Amazon dans Playnite ;
  - `ubisoft` : `Ubisoft`, `uplay`, `savegames` ;
  - `ea` : `Electronic Arts`, `EA Games`, `Origin` ;
  - `battlenet` : `Battle.net`, `Blizzard` ;
  - sinon `other` : affiché dans l'interface comme « Sans launcher / Autre » (jeux DRM-free, indépendants, itch.io, etc.).
- **Moteur de jeu (Game Engine)** : déterminé par `detect_engine` via arborescence, extensions et signatures magiques des fichiers sans impact de performance :
  - `unreal` : `GVAS`, `PlZ`, `PlM`, dossiers `Saved/SaveGames`, `WindowsNoEditor`, `Engine.ini` ;
  - `unity` : `AppData/LocalLow`, extension `.es3`, PlayerPrefs `.reg`, signatures NRBF (`\x00\x01\x00\x00\x00`, `Binary...`, `||...`) ;
  - `godot` : `AppData/Roaming/Godot`, extensions `.tres`, `.tscn`, `.pck`, signature `GDPC` ;
  - `rpgmaker` : `.rpgsave`, `.rmmzsave`, `.rxdata`, `.rvdata` ;
  - `renpy` : archives `.save` pickle / zip avec membre `log` ou `store.` ;
  - `fromsoftware` : `.sl2`, `.sl3` ;
  - `bethesda` : `.ess`, `.fos` ;
  - `source` : signature `JSAV`, `VALVE` ;
  - `sol` : signature `\x00\xbf` TCSO (Flash AMF) ;
  - sinon `custom`.

### 5.8 Sauvegarde globale & Importation sur un autre PC (`backup.rs`)

- **Sauvegarde globale (`export_all_games`)** : archive `.zip` unique contenant l'intégralité des sauvegardes des jeux sélectionnés sous `games/<id>/...` et un `manifest.json`.
- **Templates portables (`to_portable_template` / `resolve_portable_template`)** : les chemins sont convertis avec des jetons dynamiques (`{AppData}`, `{LocalAppData}`, `{LocalLow}`, `{Documents}`, `{SavedGames}`) pour être immédiatement restaurables sur un autre PC avec un compte utilisateur ou une arborescence différente.
- **Importation globale (`inspect_global_backup` / `restore_global_backup`)** : inspection interactive de l'archive, résolution des cibles sur le PC hôte, backup de sécurité préalable automatique `avant-import-global` pour tout dossier existant, extraction atomique sans risque de zip-slip (`enclosed_name`), et mise à jour de `game.json` pour la persistance immédiate.

### 5.9 Affichage & Filtres (« Mes jeux »)

- **Filtres et recherche** : recherche textuelle instantanée (nom & chemin), filtres par Launcher (Steam, Epic, GOG...), par Moteur (Unreal, Unity, Ren'Py...), par Statut (Tous, Éditables, Manquants, Connus, Perso, Heuristique), et tri dynamique (Nom A-Z / Z-A, Date, Taille, Nb fichiers).
- **Mises en page sélectionnables** : sélecteur de disposition avec persistance `localStorage` (`savevault.games_view_mode`, défaut `3`) :
  - **2 colonnes (`2`)** : cartes grand format valorisant les jaquettes 16:9 ;
  - **3 colonnes (`3`)** : équilibre standard aéré et ergonomique ;
  - **4 colonnes (`4`)** : mode compact pour très grands moniteurs ;
  - **Liste (`list`)** : lignes horizontales avec miniature, badges launcher/moteur, métadonnées et boutons d'actions rapides.
- **Responsive** : en-tête mobile avec volet latéral escamotable sur petits écrans (< md), disposition adaptative du Dashboard et des cartes de backups.

---

## 6. Sécurité des données (règle n°1 du projet)

1. **Jamais de remplacement ou de suppression sans backup**, sauf demande explicite de l'utilisateur (case décochée + avertissement rouge).
2. **Écritures atomiques** : on écrit à côté (`.part`, `.savevault_tmp`), puis on **renomme**. Jamais d'archive ou de fichier à moitié écrit.
3. **Renommer avant d'effacer** : cela détecte immédiatement un jeu resté ouvert (fichier verrouillé) au lieu de supprimer la moitié d'un dossier.
4. **Zip-slip** : tout chemin d'archive passe par `enclosed_name()` ; un chemin dangereux fait refuser l'import.
5. **Identifiants validés** : `game_id` = lettres/chiffres/`-`/`_` (`valid_id`), `backup_id` sans `/`, `\` ni `..` et finissant par `.zip`. Ne jamais construire un chemin à partir d'une chaîne du front sans validation.
6. **Suppression d'une sauvegarde** : `ensure_deletable` refuse la racine d'un disque, le dossier personnel, Documents, Bureau, Téléchargements, AppData, Saved Games, My Games, LocalLow… **et tout dossier parent de ceux-ci**. Ne jamais affaiblir cette liste.
7. **Pas de `unwrap()` / `expect()` / indexation risquée** sur des données venant de fichiers ou de chemins utilisateur : on renvoie une erreur (`msg(...)`).
8. Les opérations fichiers sont **bloquantes** : elles passent par `blocking()` (`spawn_blocking`), jamais directement dans une commande `async`.
9. Ne jamais journaliser ni envoyer le contenu des sauvegardes. L'application n'a **aucun accès réseau** et doit le rester.

---

## 7. Suppression d'une sauvegarde complète

Flux voulu (ne pas le raccourcir) :

1. Bouton corbeille sur la carte du jeu → `DeleteSaveDialog` (nom, nombre de fichiers, taille, chemin).
2. Case **« Créer un backup avant de supprimer » cochée par défaut**. Décochée : avertissement rouge et bouton « Supprimer définitivement ».
3. Backend `delete_save` : valide l'`id` → vérifie le chemin (`ensure_deletable`) → **backup `avant-suppression`** (si le backup échoue, **rien n'est supprimé**) → renomme en `*.savevault_del` → efface. Si l'effacement échoue, on remet le dossier à sa place et on renvoie l'erreur.
4. **Le jeu ne disparaît pas de la liste** : `game.json` (nom, chemin, source) est écrit à côté des backups. Au scan suivant, un jeu dont le dossier n'existe plus mais qui a des backups revient avec `missing: true` : carte grisée « Sauvegarde supprimée », **Backup** et **Éditer** désactivés, **historique** et **Importer** actifs. Restaurer un backup le remet en état normal.
5. Les jeux `missing` sont **exclus** du Dashboard, du compteur de la barre latérale et de l'éditeur. Toute nouvelle vue qui liste des jeux doit décider explicitement quoi faire des jeux `missing`.
6. « Tout supprimer » dans l'historique (`delete_all_backups`) supprime les backups d'un jeu et sa fiche, avec confirmation en deux temps.

---

## 8. Éditeur

- Formats : JSON, INI, XML, GVAS (Unreal Engine, dont Palworld et blobs zlib imbriqués), NRBF (.NET BinaryFormatter / Unity), SOL (Flash SharedObject), Ren'Py (Pickle / ZIP + re-signature ECDSA P-256), Capcom RE Engine (`DSSS` Blowfish-LE + Autostrong/Mandarin/Lime/Citrus + arbre typé `ree` + MurmurHash3_32), Remedy Northlight (`.chunk` CRC32), CD Projekt REDengine (*The Witcher 2* `DZIP`/LZF, *The Witcher 3* `SNFHFZLC`/`NXZS`, *Cyberpunk 2077* `CSAV`/`CZLF`), *GTA San Andreas Definitive Edition* (`GTASAsf*.sav`), Windows Registry / Unity PlayerPrefs (`.reg`), binaire (avec 32+ correctifs automatiques de sommes de contrôle dans `decoders/companions.rs` et détection générique `sumfind`) ; couches gzip / zlib / zstd / LZ4 / LZMA / XZ / BZip2 / Snappy / LZO1X / LZF / Oodle / `Len32Zlib` / `Len32BeZlib` / `Hex` / `NullPad` / base64 / LZString / `GameLayer` (173 variantes couvrant 570+ titres PC et consoles, cartes mémoire PS1/PS2/Saturn/Dreamcast/DSV et base Apollo de 2 400 patchs) / encodages UTF-16 retirées puis **remises à l'identique** à l'écriture, avec mise à jour des fichiers compagnons.
- **Déchiffrement automatique à l'ouverture (sans configuration)** : si un fichier se résout initialement en `Parsed::Binary`, `editor::read_save_file` lance `crypto::try_auto_decrypt_document` (scan d'en-têtes jusqu'à 256 Ko, Deflate après en-tête, `RotateBits`, `ByteSwap`, `BitNot`, `ByteShift`, `RollingXor`, solveur statistique Kasiski/IoC pour XOR multi-octets sur JSON/XML/INI sans crib, dérivation automatique de clés depuis le chemin + clés communautaires ES3/Unreal) et charge directement le document structuré dans l'éditeur avec conservation du `DecryptSpec` pour ré-encodage au sauvegarde.
- **Auto-inspection binaire (`binary::auto_inspect`)** : pour les formats propriétaires sans schéma, `BinaryScanner` extrait automatiquement les chaînes ASCII/UTF-16LE, les balises de sections 4CC et des valeurs numériques candidates modifiables directement.
- **Support Windows Registry & Unity PlayerPrefs (`.reg` / `.sav`)** :
  - Détection automatique des fichiers de registre Windows (`Windows Registry Editor Version 5.00` ou sections `[HKEY_...]`).
  - Prise en charge des fichiers encodés en **UTF-16 LE** (avec ou sans BOM `FF FE`), décompressés en UTF-8 pour l'éditeur et ré-encodés à l'identique avec préservation du BOM à l'enregistrement (*The Wind Road* / JIAYUAN).
  - Décodage des clés Unity PlayerPrefs et des valeurs typées : entiers hexadécimaux (`dword:00000780` → 1920), flottants IEEE 754 32/64 bits (`hex(4):...`), chaînes UTF-8 avec terminateur nul (`hex:45,73,63,...` → "Escape"), entiers 64 bits (`hex(b):...`), chaînes textuelles entre guillemets.
  - Dépliage automatique des lignes multi-lignes terminées par « \ » et ré-encodage fidèle.
- **Support Unreal Engine GVAS (`.sav`)** (UE4 et UE5, Palworld) :
  - Détection de la signature `GVAS`. `.sav` Palworld : en-tête de 12 octets, géré par `codec.rs` — `PlZ` (type `0x31` zlib simple / `0x32` double : `Layer::PalSav`) et `PlM` (versions récentes, compression **Oodle** : `Layer::PalOodle`, décompression par la crate `oozextract`). On ne sait pas *produire* de l'Oodle : un fichier `PlM` est réécrit en `PlZ` (comportement des outils de la communauté ; le jeu relit le zlib). L'UI l'annonce (`editor.warnOodle`).
  - Lecture **complète** : `StructProperty` (Vector / Rotator / Quat / Vector2D / LinearColor / IntPoint natifs), `ArrayProperty`, `SetProperty`, `MapProperty`, `EnumProperty`, `ByteProperty`, entiers 8 à 64 bits, `Float`, `Double`, `Bool`, `Str` / `Name`. Chemins complets (`Inventory › [2] › Qty`), clé de map dans le nom d'entrée.
  - Prudence : un conteneur qu'on ne sait pas lire **de bout en bout** (la lecture ne tombe pas exactement sur sa taille déclarée) est sauté sans rien exposer et `SaveDocument.partial` passe à vrai. Ne jamais exposer une valeur dont l'offset est incertain.
  - Écriture : taille fixe = sur place ; chaîne = « splice » puis correction de **tous** les champs `Size` englobants (`size_fields`). Valeurs hors limites refusées. Le résultat est relu (même nombre de champs) sinon rien n'est écrit.
  - Les tableaux d'octets (blobs, `RawData` de Palworld) sont consommés sans être exposés.
- **Support Unity & .NET BinaryFormatter (`NRBF`)** :
  - Détection du flux NRBF et du préfixe Unity (`Binary` + Base64, ou `||` + Base64, typique de *Yes, Your Grace* et PlayerPrefs).
  - **Fichiers multi-blobs** : prise en charge des blocs multiples sur plusieurs lignes ou sur une ligne unique délimitée par `||` (*Yes, Your Grace*) → une section `Blob N` par bloc ; seules les parties modifiées sont réécrites, séparateurs et fins de ligne conservés.
  - Lecture complète de l'arbre d'objets : `ClassWithMembersAndTypes`, `SystemClass…`, `ClassWithId`, `BinaryArray`, `ArraySinglePrimitive/Object/String`, références, nulls multiples, `BinaryLibrary`. Chaque champ a un chemin unique (`items › [1] › count`) ; `<X>k__BackingField` est affiché `X`.
  - Écriture : taille fixe sur place ; une chaîne peut changer de longueur (NRBF ne référence jamais d'octets par position, seulement des identifiants d'objets). Résultat relu avant écriture.
- **Support Flash Local SharedObject (`.sol`)** :
  - Détection du format SOL (signature `0x00 0xBF` + tag `TCSO`).
  - Extraction des variables scalaires AMF0 (Nombres f64, Booléens, Chaînes UTF-8) et modification en place.
- **Support Ren'Py (`.save` / archives ZIP / Pickle Python PVM)** :
  - Détection automatique des sauvegardes Ren'Py (archives ZIP contenant `log` ou flux pickle direct avec signature `store.*`).
  - Décompilation propre de l'en-tête et du bytecode PVM (Pickle Virtual Machine) sans exécution de code (100 % sécurisé).
  - Extraction de toutes les variables du `store` (nombres entiers, décimaux, booléens, chaînes de texte) regroupées sous `Variables` et `Système`.
  - Modification sûre des variables avec ré-encodage des opcodes et reconstruction exacte de l'archive ZIP en préservant captures et métadonnées.
- **Fonctionnalité « Coller un code » (inspirée de SaveEditOnline)** :
  - Permet de coller des codes de sauvegarde bruts (Base64, LZString RPG Maker, JSON, chaînes URL-encodées).
  - Détection automatique et déballage des couches avec chargement direct des variables dans l'éditeur.
  - Bouton « Copier le code » pour ré-encoder fidèlement le contenu modifié dans le format d'origine et le copier dans le presse-papiers.
- **Actions groupées / Modification de masse** :
  - Barre d'actions groupées (`BulkActionsBar`) pour appliquer une valeur ou un modificateur (+1k, +10k, x2, Max, Tous Vrai/Faux) à toutes les variables actuellement filtrées.
- **Deux modes pour les fichiers texte et structurés** :
  - **Mode Champs (Formulaire)** : filtres par type (Tous, Nombres, Textes, Booléens, Modifiés avec compteurs dynamiques), actions rapides sur les valeurs clés (+1k, +10k, x2, Max), et ajout de nouvelles propriétés (`AddFieldDialog`).
  - **Mode Code / Texte brut** : affichage complet avec numéros de lignes, validation syntaxique JSON en direct et bouton de formatage (« Prettify »).
- **Fichiers binaires** :
  - **Scanner de valeurs** (recherche de valeurs typées i32, i64, f32, f64, avec affinage successif).
  - **Inspecteur hexadécimal** : affichage paginé des octets par blocs de 16, adresses mémoires en hexadécimal, décodeur ASCII et saut direct à une adresse.
- Avant toute écriture : copie `.savevault.bak` + backup `avant-edition` (réglage « backup avant édition »), puis **écriture atomique**.
- « Enregistrer sous… » n'écrit jamais sur l'original.
- Un nouveau format = une variante dans `Parsed` (détectée par `parse()`), sa lecture dans `fields_of()` / `read_save_file()` et son écriture dans le chemin d'écriture de `editor.rs`. Lire ces fonctions avant de commencer.
- Les fichiers FromSoftware (`.sl2`, `.sl3`, `.co2` — *Elden Ring*, *Dark Souls*, *Armored Core VI*) sont inclus dans les fichiers éditables (taille max 64 Mo) : inspectables et modifiables via le Scanner de valeurs et l'Inspecteur Hexadécimal avec backup automatique avant édition, avec un bandeau explicatif sur les checksums internes et accès direct au dossier.
- **Écriture INI** : ligne par ligne (`patch_ini`), jamais par re-sérialisation. Commentaires, ordre, espacement, guillemets et fins de ligne conservés ; une clé absente est ajoutée à la fin de sa section.
- **Écriture JSON** : présentation d'origine conservée (`json_style` : indentation, CRLF, saut de ligne final). Un entier reste un entier (5.0 → 5, 5.5 refusé). Un indice de tableau ne peut qu'ajouter à la fin.
- **Couches** : chacune garde de quoi être remise **à l'identique** (BOM, alphabet / remplissage / retours à la ligne du base64, niveau zlib…). Les étiquettes exposées au front peuvent porter un détail (`base64:url,nopad`, `palworld:31`) : le front compare avec `layerName()` et renvoie l'étiquette telle quelle à `encode_save_code` / `edit_save_code`.
- **LZString** : la crate `lz-str` ajoute un `=` de trop ; `codec::lz_encode` refait le remplissage comme lz-string JS. Un test compare avec des vecteurs générés par lz-string 1.5 (`test-fixtures/lz_vectors.json`).
- **Codes collés** : toute modification de champs passe par `edit_save_code` (tous formats). Ne jamais ré-encoder `rawText` pour un format binaire.
- **Liste des fichiers** : `EDITABLE_EXT` + détection par le contenu (`editor::sniff`) pour les extensions inconnues ou absentes. Les fichiers `*.savevault*` ne sont jamais proposés.
- **Accès fichier** : dossier personnel, Documents / AppData / Bureau (souvent redirigés sur un autre disque), Documents publics, `ProgramData`, plus les chemins choisis par l'utilisateur (dossiers de jeux ajoutés à la main, fichier ouvert par la boîte de dialogue : commande `allow_path`). Dossiers système (`Windows`, `Program Files`, `/etc`…) **toujours** refusés.
- `MAX_FIELDS` = 30 000 ; le front ne crée les lignes d'un groupe qu'à son ouverture (`FieldGroup`).
- **Suppression ciblée de fichiers de sauvegarde (`delete_save_files` / `DeleteFilesDialog`)** :
  - Permet de supprimer un ou plusieurs fichiers individuels (ex. anciens slots de sauvegarde comme `slot1`, `slot2`...) sans toucher aux sauvegardes récentes ni supprimer le dossier complet du jeu.
  - Bouton corbeille discret au survol de chaque fichier dans la liste latérale de l'éditeur + mode de sélection groupée (« Sélectionner », « Tout cocher », « Supprimer (N) »).
  - Validation stricte de sécurité côté backend (`canonical_file.starts_with(&canonical_save)` et interdiction de sortir du dossier de sauvegarde).
  - Backup de sécurité automatique `avant-suppression-fichier` créé avant toute suppression (activé par défaut, désactivation explicite possible avec avertissement rouge).
  - Renommage atomique en `*.savevault_del` avant effacement pour détecter les verrous actifs (jeu en cours d'exécution), avec restauration immédiate si échec.
  - Nettoyage automatique des sous-dossiers devenus vides.
- **Mode Actions Rapides & Boosters par catégorie (`QuickFieldEditor`)** (Inspiré de paradoxie/saveeditor) :
  - Classement visuel automatique des champs en 5 domaines clés du jeu : 💰 **Argent & Or**, ⭐ **Niveau & XP**, ⚔️ **Stats & Combat**, 🎒 **Objets & Stock**, 🚩 **Flags & Progrès**.
  - Boosters instantanés groupés par catégorie : `+10k`, `+100k`, `Max 999k`, `99M`, `Niveau 99`, `Max XP`, `Stats x2`, `+50`, `Objets x99`, `Tout débloquer` (vrai/faux).
  - Contrôles numériques interactifs avec pas-à-pas `[-]` et `[+]` et réinitialisation rapide.
- **Assistant Comparateur Diff Avant / Après (`DiffWizardDialog`)** (Inspiré de paradoxie/saveeditor) :
  - Permet de localiser immédiatement la variable exacte d'une statistique, de l'or ou d'un objet en comparant deux sauvegardes (ex: avant et après une dépense ou un gain d'XP).
  - Modes de comparaison flexibles :
    - Comparaison de la sauvegarde active avec un autre slot du jeu, un backup de l'historique ou un fichier choisi sur disque.
    - Comparaison arbitraire entre deux fichiers sur le disque (Fichier Avant / Fichier Après).
  - Détection automatique des deltas numériques (`+10`, `-5`), calcul du niveau de confiance et étiquetage de domaine.
  - Action directe 1-clic : injection et application immédiate de la valeur sélectionnée dans l'éditeur actif.
- **Inspecteur spécialisé RPG Maker (`RpgMakerInspector`)** (Inspiré de paradoxie/saveeditor) :
  - Détection automatique des structures RPG Maker (`$gameParty`, `$gameActors`, `$gameVariables`, `$gameSwitches` ou archives `.rpgsave` LZ-String).
  - 5 sous-panneaux dédiés :
    1. **Équipe & Or** : trésorerie de l'équipe (`_gold`) avec boosters +10k, +100k, Max (9 999 999) et suivi des pas (`_steps`).
    2. **Héros** : gestion de chaque personnage avec nom, niveau, PV / PM actuels et maximaux, et booster « Équipe Niveau 99 ».
    3. **Objets & Équipements** : inventaire complet d'objets, armes et armures avec action « Tous les objets x99 » et formulaire d'ajout d'objet par ID.
    4. **Variables du jeu** : tableau filtrable de toutes les `$gameVariables` avec édition en place.
    5. **Interrupteurs (Switches)** : bascule interactive des drapeaux booléens avec recherche d'interrupteur.
- **Recherche avancée avec bascule Valeur exacte / Nom** :
  - Bouton cible permettant de basculer la recherche entre filtre textuel classique et recherche par valeur numérique/textuelle exacte (idéal quand le joueur sait qu'il a par exemple exactement 420 pièces d'or en jeu).
- **Studio de déchiffrement universel (`crypto.rs` / `DecryptDialog.tsx`)** :
  - Cryptanalyse automatique sans clé : entropie de Shannon, aperçu Hex/ASCII des 64 premiers octets, détection d'en-têtes personnalisés jusqu'à 4096 octets (`GVAS`, `PlZ`, `PlM`, `NRBF`, `GZip`, `Zlib`, `ZIP`, `SQLite`) avec conservation exacte des octets d'en-tête (`HeaderOnly`), cassage `XOR` 1 octet (avec décalages `0..16o`) et multi-octets par texte clair connu (*crib dragging* auto et interactif `crack_xor_with_crib`), `ByteShift`, `NOT`, et test de mots de passe courants Unity ES3.
  - Déchiffrement & ré-chiffrement aller-retour à l'enregistrement : **Unity Easy Save 3** (AES-128-CBC + PBKDF2-HMAC-SHA1 100 itérations), **Unreal Engine** (AES-256-ECB / CBC), **Godot / Custom** (AES-CFB / CTR, MD5/SHA-256), **XOR**, **RC4**, **ROT**, **NOT**.
- **Accès direct Explorateur (`open_save_folder`)** : si le chemin pointe sur un fichier, il résout son dossier parent (`p.parent()`) pour ouvrir directement le dossier où se trouvent les fichiers de sauvegarde (nettoyé du préfixe `\\?\` sous Windows).

---

## 9. Interface (React / Tailwind)

### Thème
- **Aucune couleur en dur** (`text-zinc-*`, `bg-white/…`, `#hex`). Utiliser les jetons : `text-fg`, `text-fg-muted`, `text-fg-faint`, `border-ink/10`, `bg-well`, `bg-accent`, `text-accent-soft`, `bg-void`, `bg-surface`…
- Ils suivent automatiquement le mode clair/sombre et l'accent choisi (variables CSS dans `index.css`, écrites par `theme.tsx`).
- **Exception assumée** : les états d'alerte/danger utilisent `rose-*` (et `amber-*` pour l'avertissement), avec une variante `dark:` pour rester lisibles dans les deux modes (voir `Button variant="danger"`).
- Nouvelle couleur d'accent : une entrée dans `PALETTES` + `settings.accent.<id>` dans **chaque** dictionnaire.

### Traductions
- **Aucun texte en dur** dans les composants : tout passe par `t("clé")` (dans un composant) ou `tr("clé")` (hors composant : toasts, helpers).
- Toute nouvelle clé est ajoutée **dans les trois dictionnaires** (`fr`, `en`, `es`). Le typage `Dict` fait échouer la compilation s'il en manque une.
- Pluriels : `clé.one` / `clé.other`, appelés avec `t("clé", { count })`.
- Les libellés de backup (`avant-suppression`…) sont traduits via `backupLabel()` : ajouter un `case` pour toute nouvelle étiquette.
- Nouvelle langue : voir le README (`Lang`, `LANGUAGES`, `LOCALES`, dictionnaire complet).

### Composants et comportement
- Réutiliser `Dialog`, `Button` (variantes `primary`, `glass`, `ghost`, `danger`), `Switch`, `Cover`.
- Un bouton **icône seule** a toujours un `aria-label` et un `title`.
- Toute action destructive passe par une **confirmation** (dialogue ou double clic explicite).
- Toute action asynchrone gère `busy`, affiche un toast de succès **et** d'erreur (`errMsg(e)` en description).
- Après une action qui modifie des fichiers : `await rescan()`.
- `localStorage` : `savevault.settings` (`backupBeforeEdit`, `maxBackups`, `customPaths`, `steamCoversEnabled`, `defaultEditorTab`), `savevault.theme`, `savevault.lang`, `savevault.steam_apps`, `savevault.games_cache`, `savevault.games_view_mode`, toujours dans un `try/catch`.
- **Respect de « mouvement réduit »** : dans `index.css`, la règle `prefers-reduced-motion` doit garder `animation-iteration-count: 1` (sans elle, `animate-spin` / `animate-pulse` clignotent à 0,01 ms en boucle).
- `api.ts` : chaque nouvelle commande Tauri ajoute aussi une valeur dans le **mode démo**, pour que `npm run dev` continue de fonctionner dans un navigateur.
- **Feuille de route** : voir [ROADMAP.md](ROADMAP.md) pour les prochaines évolutions prévues.

---

## 10. Backend Rust — conventions

- Les commandes Tauri sont fines : validation des arguments, puis appel d'une fonction des modules (`backup::…`, `editor::…`) via `blocking()`.
- Les erreurs sont des `AppError` sérialisées en **texte français** : elles s'affichent telles quelles dans un toast. (Limite connue : elles ne sont pas traduites selon la langue choisie.)
- Les arguments de commandes sont en `snake_case` côté Rust et en `camelCase` côté `invoke` (`game_id` ↔ `gameId`).
- Une nouvelle commande doit être ajoutée à `generate_handler![]` dans `lib.rs` **et** à `api.ts`.
- Tests : dossiers temporaires uniques (`std::env::temp_dir()` + `process::id()`), nettoyés à la fin, indépendants de l'OS (séparateurs natifs via `PathBuf`, pas de chemin `C:\` en dur).

---

## 11. Checklist de fin de tâche

- [ ] `npx tsc --noEmit` sans erreur
- [ ] `npm run build` réussi
- [ ] `cargo test` (dans `src-tauri`) réussi, sans avertissement, si du Rust a changé
- [ ] Nouvelles clés de traduction présentes en **FR, EN et ES**
- [ ] Aucune couleur en dur, aucun texte en dur
- [ ] Toute écriture/suppression de fichier a un backup, une écriture atomique et une confirmation
- [ ] Nouveau comportement de détection = nouveau test
- [ ] README et cette fiche mis à jour si une règle ou l'architecture change

---

## 12. À ne jamais faire

- Supprimer, remplacer ou écraser des fichiers de joueur sans backup ni confirmation.
- Accepter un chemin ou un identifiant venant du front sans le valider.
- Suivre des liens symboliques ou parcourir sans limite `Documents` / `AppData`.
- Assouplir la détection en AppData (`.dat`, noms « save »…) ou la liste des dossiers protégés.
- Changer le calcul de l'`id` d'un jeu sans migration des backups.
- Ajouter un accès réseau, de la télémétrie ou du suivi.
- Ajouter un chemin de jeu « à peu près » dans `known_games.json`.
- Écrire un texte d'interface sans le traduire dans les trois langues.
- Déclarer une tâche terminée sans avoir lancé les vérifications de la section 11.
