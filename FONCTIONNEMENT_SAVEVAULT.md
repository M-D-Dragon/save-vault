# Guide complet de SaveVault (`v0.1.1 LTS`)

**SaveVault** est une application de bureau **Tauri 2 (Rust) + React 18 / TypeScript** conçue pour **détecter, sécuriser, sauvegarder, éditer et organiser** les sauvegardes de jeux PC sans risque de perte de progression.

> **Version actuelle : `v0.1.1` (branche LTS / Stabilité + Mode Night / Mises à jour GitHub).**  
> Aucune télémétrie réseau n'est envoyée sur vos sauvegardes : tout s'exécute localement sur votre machine.

---

## 1. Architecture & Fonctionnement général

```
Interface React (src/)  <── Tauri IPC ──>  Backend Rust (src-tauri/src/)
   ├─ Dashboard / Games                       ├─ games.rs (détection multi-sources)
   ├─ Backups & Import intelligent            ├─ backup.rs (ZIP atomiques, rotation, garde)
   ├─ Editor + Studio de déchiffrement        ├─ codec.rs / crypto.rs / formats spécialisés
   ├─ Media Vault (captures & clips)          ├─ media.rs (indexation in-place sans copie)
   └─ Paramètres & Guide LTS                  └─ error.rs (erreurs typées i18n)
```

---

## 2. Détection des jeux (`src-tauri/src/games.rs`)

Au démarrage (ou via **Rescanner**), SaveVault parcourt vos emplacements en trois passes sans jamais compter un même dossier deux fois :
1. **Base connue (`known_games.json`)** : résout les jetons `{Documents}`, `{AppData}`, `{LocalAppData}`, `{LocalLow}`, `{SavedGames}`, `{Steam}`, `{Home}` et les jokers `*`.
2. **Dossiers ajoutés manuellement (`source: "custom"`)** : vos chemins personnels épinglés dans *Mes jeux* ou *Paramètres*.
3. **Heuristique bornée (`source: "heuristic"`)** :
   - analyse `Documents`, `My Games`, `Documents publics`, `Saved Games`, `AppData\LocalLow` et `AppData\Roaming/Local` (en mode strict pour éviter les faux positifs) ;
   - gère les dossiers d'éditeurs (`KoeiTecmo`, `Capcom`, `JutsuGames`, etc.) ;
   - identifie automatiquement le **launcher** (Steam, Epic, Xbox PC/WGS, GOG, Ubisoft, EA, Battle.net, Amazon, DRM-Free/Autre) et le **moteur** (Unreal, Unity, Godot, RPG Maker, Ren'Py, Creation Engine, REDengine, FromSoftware, Insomniac, etc.).

**Règles de sûreté de détection :**
- Les liens symboliques ne sont jamais suivis (`file_type()`).
- Les dossiers système et temporaires `*.savevault_tmp` / `.savevault_old` / `.savevault_del` sont ignorés.

---

## 3. Coffre de Backups & Sécurité des données (`src-tauri/src/backup.rs`)

Toute modification ou suppression passe par des garde-fous stricts :

- **Backups ZIP atomiques** : chaque archive est écrite d'abord dans un fichier temporaire `.part` avant d'être renommée définitivement (`fs::rename`), ce qui empêche toute archive corrompue en cas de coupure.
- **Sauvegarde automatique préalable** :
  - `avant-edition` avant d'écraser un fichier modifié dans l'éditeur (désactivable dans *Paramètres*, activé par défaut) ;
  - `avant-restauration` avant de restaurer une ancienne archive ;
  - `avant-suppression` / `avant-suppression-fichier` avant suppression (option cochée par défaut) ;
  - `avant-import-global` lors d'un import multi-PC.
- **Épinglage (« Coffre-fort »)** : épinglez vos sauvegardes clés (`pinned.json`) pour qu'elles soient **exclues de la rotation automatique** (limite configurable : 5, 10, 20, 50 ou illimité).
- **Garde `ensure_deletable`** : interdit catégoriquement la suppression ou le remplacement de disques entiers, `Home`, `Documents`, `Bureau`, `Téléchargements`, `AppData`, `Saved Games`, `Windows`, `Program Files`, `ProgramData`, `Steam/userdata`, **ainsi que tout chemin contenant `..` ou tout dossier parent protégé**.
- **Anti Zip-Slip** : lors d'une restauration ou d'un import ZIP, chaque entrée passe par `enclosed_name()` afin de bloquer toute extraction hors du dossier cible.
- **Miroir Cloud local** : si configuré dans *Paramètres*, chaque nouveau backup est copié automatiquement vers un dossier synchronisé (OneDrive, Google Drive, NAS, disque externe).
- **Mode Portable** : placez un dossier nommé **`SaveVaultData`** à côté de l'exécutable `save-vault.exe` pour stocker tous les backups localement en mode portable.

---

## 4. Éditeur multi-formats & Déchiffrement (`editor.rs`, `codec.rs`, `crypto.rs`)

### 4.1 Filtrage et tri des fichiers de l'éditeur
Dans le panneau latéral gauche de l'**Éditeur**, vous disposez maintenant de :
- un **filtre instantané par nom ou sous-dossier** (ex. taper `Career`, `Stories`, `slot0`) ;
- un **sélecteur de tri** persistant (`savevault.editor_file_sort`) :
  - **Nom (A → Z)** / **Nom (Z → A)**
  - **Date (Plus récent)** / **Date (Plus ancien)**
  - **Taille (Plus volumineux)**
- avec affichage de la date de modification (`modified`) et sélection multiple filtrée.

### 4.2 Formats et moteurs reconnus automatiquement
| Format / Jeu | Couches & Codec | Édition possible |
|---|---|---|
| **JSON** | Brut, GZip, Zlib, Zstd, Deflate, Base64, URL, UTF-16 | Champs, Édition rapide, Brut, Ajout de champs |
| **鬼谷八荒 *Tale of Immortal*** | Préfixe `.cache` 21o + clé modulaire 23o + GZip | **JSON complet** (Édition rapide & Champs) |
| **XML (*911 Operator*, *Stardew*…)** | Balises imbriquées numérotées + attributs (`@cityId`) | Édition rapide (`cash`, `baseIncome`, `experience`…), Champs, Brut |
| **INI / Config / `.reg` PlayerPrefs** | INI / UTF-16 LE avec BOM | Édition non destructive |
| **Unreal Engine 4 / 5 (`GVAS` / *Palworld*)** | `PlZ` / `PlM` (Oodle → PlZ), AES-256 ECB | Inspecteur Unreal + Champs + réécriture des tailles |
| **Unity (`NRBF`, `.es3`, multi-blobs)** | Préfixes `Binary` / `||`, AES-PBKDF2 | Inspecteur Unity + Champs |
| ***Attack on Titan 2* (`WIN0000.dat`)** | LCG 32 bits + `sum16` auto-recalculé | `koei_aot2.rs` : modification `u32` sur place |
| **Fallout / Skyrim (`.fos`, `.ess`, `SAVE.DAT`)** | Creation Engine / Fallout 1-2 | Édition sur place sûre sans casser les offsets |
| **FromSoftware (`BND4` `.sl2` / `.sl3`)** | Conteneur chiffré AES-CBC + **recalcul MD5** | Inspecteur FromSoftware + Checksums |
| **CD Projekt (`CSAV`, `SNFHFZLC`), Insomniac (`DAT1`), Ren'Py, RPG Maker, Flash `.sol`, Minecraft NBT, SQLite** | Spécialisés (LZ4, Pickle PVM, LZString, SQLite) | Inspecteurs dédiés, éditeur de tables SQLite, édition sur place |
| **Binaire inconnu** | — | Scanner de valeurs (`i32`/`i64`/`f32`/`f64`), Inspecteur Hex + Diff vs backup |

### 4.3 Studio de déchiffrement universel
En cliquant sur **Déchiffrer** (`Decrypt`), vous pouvez :
- tester automatiquement **tous les algorithmes** en un clic (**« Tout tester (Auto) »** : AES-ECB/CBC/CTR/CFB, ChaCha20, XTEA, DES/3DES, Blowfish, XOR/Rolling XOR, RC4, ROT, Unity ES3, Unreal, etc.) avec classement par score de pertinence ;
- sauvegarder vos clés dans le **Trousseau crypto** local pour réouverture automatique.

---

## 5. Productivité, Media Vault & Raccourcis

- **`Ctrl + K`** : palette de commandes globale (accès rapide à n'importe quelle page ou jeu).
- **`Ctrl + Z` / `Ctrl + Y`** : annulation / rétablissement multi-niveaux dans l'éditeur.
- **`Ctrl + S`** : sauvegarde sécurisée avec backup préalable.
- **Media Vault** : regroupe vos captures et clips Steam, NVIDIA, Xbox Game Bar et dossiers perso par jeu (dédoublonnage SHA-256 sans copier les fichiers), avec pont temporel vers le backup le plus proche.
- **Langues & Thèmes** : **FR / EN / AR / PT-BR / ES / DE / JA / ZH**, mode Clair / Sombre / Système et 6 palettes d'accent.

---

## 6. Stabilité LTS (`v0.1.0`) & CI/CD

- **Audit de sécurité vérifié** :
  - Écritures atomiques (`.savevault.tmp` / `.part` → `rename`) ;
  - Garde `ensure_deletable` durcie contre `..` et répertoires OS/utilisateurs ;
  - Protection Zip-Slip (`enclosed_name()`) ;
  - Permissions Tauri minimales (`src-tauri/capabilities/default.json` : `core:default`, `dialog:default`).
- **Build & Packaging multiplateforme** (`.github/workflows/ci-release.yml`) :
  - Validation automatique sur Windows, Linux et macOS (`tsc --noEmit`, `vite build`, `cargo test`) ;
  - Génération d'installeurs Windows (NSIS/MSI), Linux (AppImage/deb) et macOS (`.dmg`) tout en maintenant la version **`0.1.0`**.
