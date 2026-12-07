# SaveVault (`v0.1.3 LTS`) — Save Manager, Decryptor & Editor (Tauri 2 + React)

**SaveVault** est une application de bureau (Windows en priorité) conçue pour **détecter**, **sauvegarder**, **restaurer**, **déchiffrer** et **éditer** en toute sécurité les sauvegardes de jeux PC — 100 % hors-ligne pour vos fichiers de jeu (zéro télémétrie).

> **Téléchargements prêts à l'emploi** : récupérez l'installeur Windows (`.msi` ou NSIS `-setup.exe`) ou l'exécutable autonome (`save-vault.exe`) dans l'onglet **[Releases](../../releases)** de ce dépôt.

---

## Prérequis (développement)
- Node 18+ et Rust stable (<https://rustup.rs>)
- Windows : WebView2 (inclus dans Windows 10/11) et Build Tools C++ ; Linux : `libwebkit2gtk-4.1-dev` et dépendances Tauri

## Lancer & compiler
```bash
npm install
npm run tauri dev      # application complète (Rust + React)
npm run dev            # interface seule dans le navigateur (données de démonstration)
npm run build          # vérification TypeScript + build Vite
cd src-tauri && cargo test   # tests unitaires Rust
npm run tauri build    # exécutable release + installeurs MSI / NSIS
```

---

## Architecture

| Fichier / Dossier | Rôle |
|---|---|
| `src-tauri/src/games.rs` | Détection multi-couches (`known_games.json`, dossiers perso, heuristique) + détection Launcher (manifestes locaux Steam/Epic, Playnite, Xbox, GOG…) et Moteur |
| `src-tauri/src/backup.rs` | Backup zip atomique, restauration, import intelligent, sauvegarde globale portable (`.zip` multi-jeux), épinglage (`pinned.json`), garde anti-suppression `ensure_deletable` |
| `src-tauri/src/codec.rs` | Détection/retrait des couches (`gzip`, `zlib`, `zstd`, **`LZ4 Frame`**, **`Len32+Zlib` LE/BE**, `deflate`, `base64`, **`Hex`**, **`NullPad`**, `LZString`, préfixes Unity `Binary`/`||`, UTF-16, Palworld `PlZ`/`PlM`, Koei AOT2, Tale of Immortal `.cache`) et ré-encodage à l'identique |
| `src-tauri/src/crypto.rs` | Déchiffrement **automatique à l'ouverture** & cryptanalyse pure Rust (`AES-128/192/256`, **ChaCha20**, **XTEA**, **DES/3DES**, **Blowfish**, **Rolling XOR**, **RotateBits**, **ByteSwap**, solveur statistique **Kasiski/IoC** XOR multi-octets sans crib, Unity ES3, Unreal AES/en-tête, Godot, XOR, RC4, ROT, Crib) |
| `src-tauri/src/editor.rs` | Lecture/écriture unifiée (JSON, INI, XML, GVAS + zlib imbriqué, NRBF, SOL, Ren'Py, Registry `.reg`, AOT2, Total War ESF, Capcom RE Engine, Remedy Northlight, GTA SA DE, Bethesda, BND4, REDengine, DAT1, NBT, MessagePack, SQLite, binaire), diff vs backup, encodage/décodage de codes |
| `src-tauri/src/esf.rs` | Analyseur/éditeur sur place **Total War ESF** (`Napoleon: Total War`, `Empire: Total War`, `0xABCE`/`ABCF`/`ABCA`) |
| `src-tauri/src/reengine.rs` / `northlight.rs` / `gtasa_de.rs` | Déchiffreur Blowfish-LE & MurmurHash3_32 Capcom **RE Engine (`DSSS`)**, éditeur Remedy **Northlight `.chunk`** (CRC32) et ***GTA San Andreas DE*** (`GTASAsf*.sav`) |
| `src-tauri/src/koei_aot2.rs` | Analyseur et éditeur sur place *Attack on Titan 2* (`WIN0000.dat` LCG + recalcul `sum16`) |
| `src-tauri/src/xml.rs` | Analyseur/modificateur XML hiérarchique avec numérotation des conteneurs répétés et attributs (*911 Operator*, *Stardew Valley*…) |
| `src-tauri/src/sqlite.rs` | Éditeur SQLite visuel (`.sqlite` / `.db`) avec transactions atomiques |
| `src-tauri/src/bethesda.rs` | Analyseur/éditeur sur place Fallout 1/2/3/NV/4 & Skyrim (`.fos` / `.ess` / `SAVE.DAT`) |
| `src-tauri/src/bnd4.rs` | Analyseur/modificateur FromSoftware `BND4` (`.sl2` / `.sl3`, recalcul MD5 automatique) |
| `src-tauri/src/dat1.rs` / `redengine.rs` / `nbt.rs` / `msgpack.rs` | Support Insomniac `DAT1`, CD Projekt *Witcher 3* / *Cyberpunk 2077*, *Minecraft* NBT et MessagePack |
| `src-tauri/src/wgs.rs` | Détection & indexation des conteneurs Xbox PC / Microsoft Store (`SystemAppData/wgs/container.*`) |
| `src-tauri/src/media.rs` | Indexation non-destructive (*in-place*) des captures d'écran et vidéos par jeu (Steam, NVIDIA, Xbox Game Bar groupée par jeu, dossiers perso) |
| `src-tauri/src/gvas.rs` / `nrbf.rs` / `renpy.rs` / `reg.rs` / `sol.rs` | Analyseurs/modificateurs Unreal UE4/UE5 + Palworld, .NET `BinaryFormatter`, Ren'Py Pickle/ZIP, Windows `.reg` UTF-16 LE et Flash AMF `.sol` |
| `src-tauri/src/binary.rs` | Scanner de valeurs binaires (`i32`/`i64`/`f32`/`f64`), **auto-inspecteur heuristique** (`auto_inspect`: chaînes, sections 4CC et valeurs candidates), inspecteur hexadécimal paginé, **Diff Binaire** vs backup et checksums |
| `src-tauri/src/error.rs` | `AppError::Coded`, erreurs structurées traduites |
| `src-tauri/src/lib.rs` | Commandes Tauri asynchrones (`spawn_blocking`) et ouverture directe dans l'explorateur / lecteur externe |
| `src/lib/api.ts` | Types TypeScript + appels `invoke` + `convertFileSrc` (`mediaUrl`) + mode démo navigateur |
| `src/lib/steam.ts` | Récupération des jaquettes Steam CDN & Epic Games (`api.egdata.app`) avec cache local |
| `src-tauri/src/updater.rs` / `src/lib/updater.ts` | Vérificateur & auto-installeur GitHub Releases avec contrôle SHA-256 et notes de version (inspiré de `craft-launcher`) |
| `src/lib/store.tsx` | État global (jeux détectés, favoris, trousseau crypto, dossiers média, canal de mise à jour, paramètres persistés) |
| `src/lib/i18n/` | Traductions **FR / EN / AR / PT-BR / ES / DE / JA / ZH**, pluriels, formatage des tailles et dates |
| `src/lib/theme.tsx` | Thème spatial glassmorphism : mode système / sombre / clair + 6 palettes d'accent (variables CSS) |
| `src/pages/*` | `Dashboard`, `Games`, `MediaVault` (Captures & Clips par jeu), `Backups` (Coffre, épinglage & Archive Globale), `Editor`, `SettingsPage` |
| `src/components/*` | `OnboardingDialog`, `CommandPalette` (`Ctrl+K`), `GameCard`, `BackupsDialog`, `editor/*` (`DecryptDialog`, `QuickFieldEditor`, `EngineInspectors`, `SqliteInspector`, `RpgMakerInspector`, `DiffWizardDialog`, `BinaryScanner`, `HexInspector`, `RawTextEditor`, `BulkActionsBar`, `PasteCodeDialog`, `DeleteFilesDialog`) |

---

## Documentation associée
- **[FONCTIONNEMENT_SAVEVAULT.md](FONCTIONNEMENT_SAVEVAULT.md)** : guide complet d'utilisation et d'architecture (`v0.1.0 LTS`).
- **[AGENTS.md](AGENTS.md)** : règles strictes d'architecture, sécurité des données, détection, UI/UX et checklist de validation.
- **[ROADMAP.md](ROADMAP.md)** : feuille de route complète (`v0.1.0 LTS` atteint).
- **[CLAUDE.md](CLAUDE.md)** : pointeur de contexte vers `AGENTS.md`.
- **[src-tauri/test-fixtures/README.md](src-tauri/test-fixtures/README.md)** : origine et licences des fichiers de test.

---

## Fonctionnalités principales

### Gestion & Sécurité des sauvegardes
- **Détection intelligente** : `known_games.json` + dossiers manuels + heuristique bornée + lecture locale des manifestes Steam (`libraryfolders.vdf`, `appmanifest_*.acf`, `userdata`) et Epic Games (`Manifests/*.item`) pour identifier le vrai launcher.
- **Sauvegardes & Restauration atomiques** : archives `.zip` horodatées, backup automatique avant remplacement ou édition, protection zip-slip et renommage atomique.
- **Installation intelligente de sauvegardes téléchargées (`SmartImportDialog`)** : import d'une archive `.zip`, d'un dossier ou d'un fichier téléchargé sur Internet avec reconnaissance automatique du jeu correspondant (ou sélection manuelle du jeu / dossier cible).
- **Media Vault (« Captures & Clips »)** : galerie groupée par jeu (Steam, NVIDIA, Xbox Game Bar, dossiers perso) avec lecteur vidéo intégré et choix dans les Paramètres (*Jeux uniquement* vs *Toutes les images & vidéos du PC*).
- **Sauvegarde globale portable** : export multi-jeux dans un `.zip` unique avec jetons portables (`{Documents}`, `{LocalAppData}`, `{SavedGames}`…) pour migrer facilement d'un PC à un autre.
- **Suppression complète ou ciblée** : suppression d'un dossier complet (le jeu reste visible et restaurable en état `missing`) ou nettoyage de vieux slots individuels depuis l'éditeur, toujours avec backup préalable par défaut.
- **Accès direct Explorateur** : bouton sur les cartes de jeux, dans la barre d'en-tête de l'Éditeur (ouvre directement le dossier contenant le fichier de sauvegarde actif) et dans les Paramètres (coffre et dossiers suivis).

### Studio de déchiffrement universel (`crypto.rs` & `DecryptDialog`)
- **Diagnostics & Cryptanalyse automatique** : calcul d'entropie de Shannon, détection d'alignement AES/ES3, aperçu hex/ASCII des 64 premiers octets, scan de signatures imbriquées jusqu'à 4 Ko (`GVAS`, `PlZ`, `PlM`, `NRBF`, `GZip`, `Zlib`, `ZIP`, `SQLite`), cassage automatique `XOR` 1 octet et multi-octets par texte clair connu, décalages `ByteShift` / `NOT`, et mots de passe ES3 courants.
- **Attaque XOR par mot connu (Crib)** : saisissez un texte connu dans la sauvegarde (nom du personnage, `gold`, `GVAS`…) pour retrouver la clé XOR répétitive.
- **Chiffrements supportés aller-retour (déchiffrement + ré-chiffrement à la sauvegarde)** :
  - **Unity Easy Save 3 (`.es3`)** : `AES-128-CBC` + `PBKDF2-HMAC-SHA1` (100 itérations, sel = IV).
  - **Unreal Engine** : `AES-128/192/256` (`ECB`, `CBC`, `CTR`, `CFB`) + conteneurs à en-tête binaire personnalisé (`header_skip`) préservé à l'identique.
  - **Godot / Indés** : `AES-CFB` (MD5 / SHA-256), `XOR`, `RC4`, `ByteShift`, `BitNot`, enveloppes texte `Base64` / `Hex`.

### Éditeur multi-formats & Outils avancés
- **Formats structurés** : JSON, INI, Unreal Engine `GVAS` (UE4/UE5 + Palworld `PlZ`/`PlM`), Unity `.NET BinaryFormatter` (`NRBF` simple et multi-blobs), Windows Registry / PlayerPrefs (`.reg` UTF-16 LE), Ren'Py (`.save` ZIP / Pickle PVM), Flash `.sol`, RPG Maker (`.rpgsave` / `.rmmzsave` LZString).
- **Vues spécialisées** : *Actions rapides* (5 domaines de jeu + boosters instantanés), *Inspecteur RPG Maker*, *Tous les champs* (filtres par type, recherche par valeur exacte, actions groupées), *Texte brut* (validation JSON live), *Changements & Diff*, *Assistant Comparateur Avant/Après* (`DiffWizardDialog`), *Coller un code*, *Scanner de valeurs binaires* et *Inspecteur hexadécimal*.
- **Raccourci `Ctrl+S`** pour enregistrer rapidement depuis n'importe quel onglet de l'éditeur.

### Paramètres & Personnalisation
- **Bento Settings Hub** : langue (`FR` / `EN` / `ES`), mode (`Système` / `Sombre` / `Clair`), 6 palettes d'accent, gestion des backups, contrôle des jaquettes Steam (activation + vidage de cache), onglet d'ouverture par défaut de l'éditeur, gestion des dossiers personnalisés et statistiques du coffre.

---

## Ajouter un jeu, une langue ou un format
- **Ajouter une langue** : dans `src/lib/i18n.tsx`, ajouter son code à `Lang`, `LANGUAGES` et `LOCALES`, puis fournir un dictionnaire complet (typage `Dict`).
- **Ajouter une couleur d'accent** : entrée dans `PALETTES` (`src/lib/theme.tsx`) + `settings.accent.<id>` dans chaque dictionnaire.
- **Ajouter un jeu connu** : entrée vérifiée dans `src-tauri/known_games.json` avec `{Documents}`, `{AppData}`, `{LocalAppData}`, `{LocalLow}`, `{SavedGames}`, `{Home}`.
- **Ajouter un format d'éditeur** : variante dans `Parsed` (`src-tauri/src/editor.rs`), lecture dans `fields_of()` et écriture dans `apply_changes()`.

---

## Limites connues
- Les messages d'erreur renvoyés par le backend Rust (`src-tauri/src/*.rs`) sont en français quelle que soit la langue de l'interface (voir `ROADMAP.md` pour l'internationalisation par codes d'erreur).
- Les formats propriétaires compressés/checksumés sans clé publique connue (ex. `.sl2` FromSoftware avec checksum interne, ou certains `.dat` Koei Tecmo) ne sont pas décodés automatiquement en champs nommés ; ils restent éditables via le **Scanner de valeurs** et l'**Inspecteur hexadécimal**, et entièrement sauvegardables/restaurables.
- Les fichiers INI sont modifiés ligne par ligne (commentaires, ordre et guillemets conservés) ; les fichiers JSON conservent leur style d'origine (indentation, CRLF, entiers).
