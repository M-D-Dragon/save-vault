# ROADMAP — SaveVault (v0.2 → v1.0)

Feuille de route complète et progressive pour amener **SaveVault** jusqu'à une **v1.0** de référence tout en respectant ses principes fondateurs : **zéro télémétrie**, **écritures atomiques**, **backups systématiques** et **architecture modulaire Rust + React**.

---

## État actuel (v0.1.0 — Version de développement active)
- **Détection multi-couches** : `known_games.json`, dossiers manuels, heuristique bornée + manifestes locaux Steam (`libraryfolders.vdf`, `appmanifest_*.acf`, `userdata`), Epic Games (`Manifests/*.item`), Playnite & **Xbox PC / Microsoft Store (`SystemAppData/wgs` + résolution des `container.*`)**.
- **Coffre de backups** : archives `.zip` atomiques, restauration, import, **installation intelligente de sauvegardes externes (`inspect_external_save` / `SmartImportDialog`)**, sauvegarde globale portable multi-PC, **backups épinglés** (exclus de la rotation auto), suppression complète (`missing`) ou ciblée de slots.
- **Media Vault (« Captures & Clips » par jeu)** : indexation *in-place* (zéro duplication) des images et clips vidéo depuis Steam, NVIDIA, Xbox Game Bar et dossiers personnalisés, groupés par jeu avec lecteur vidéo `<video>` intégré + lecteur système externe, et choix du périmètre d'albums (*Jeux uniquement* vs *Toutes les captures Xbox Game Bar / PC*) dans Paramètres.
- **Éditeur multi-formats & Productivité** : JSON, INI, Unreal `GVAS` (UE4/UE5 + Palworld `PlZ`/`PlM`), Unity `NRBF`, Ren'Py, RPG Maker, Flash `.sol`, Registry `.reg`, Xbox `WGS`, Binaire (Scanner de valeurs + **Inspecteur Hex avec Diff binaire vs backup**), **Undo / Redo (`Ctrl+Z`/`Ctrl+Y`)**, **Palette de commandes (`Ctrl+K`)**, **Favoris**.
- **Studio de déchiffrement universel (`crypto.rs`)** : AES-128/192/256 (`ECB`/`CBC`/`CTR`/`CFB`), **ChaCha20**, **XTEA**, **DES / 3DES**, **Rolling XOR**, **LZ4 Frame**, Unity ES3 (`PBKDF2-SHA1`), XOR, RC4, ROT, NOT, en-têtes (`header_skip`), **Trousseau de clés sauvegardées**, cryptanalyse auto & Crib XOR.
- **Interface spatiale** : thème glassmorphism clair/sombre + 6 palettes d'accent, traductions FR/EN/ES, Dashboard & Settings Hub Bento.

---

## Phase 1 — Déchiffrement Avancé & Compression Moderne
*Objectif : couvrir la quasi-totalité des algorithmes de chiffrement et de compression rencontrés dans les jeux PC.*

- [x] **Compression LZ4 Frame** (`04 22 4D 18`) intégrée au pipeline post-déchiffrement (`crypto.rs`).
- [x] **Compression Zstandard (`zstd`)** (détection magique `28 B5 2F FD`, UE5 / jeux récents — `codec.rs`).
- [x] **Nouveaux chiffrements pure Rust** :
  - [x] **DES / Triple-DES (3DES)** et **XTEA** + **ChaCha20** + **Rolling XOR**.
  - [x] **Blowfish (ECB/CBC)** + détection explicite des verrous matériels **Windows EFS** (`[CODE:EFS_LOCKED]`).
- [x] **Checksums & Intégrité automatique** :
  - Détection, vérification et recalcul automatique après édition : **CRC32**, **Adler32**, **MD5**, **SHA-1**, **SHA-256** et **FromSoftware BND4 (`.sl2` / `.sl3`)** (`binary.rs`).

---

## Phase 2 — Trousseau Crypto, SQLite & Formats Structurés
*Objectif : ne plus jamais devoir ressaisir une clé et éditer les bases de données et formats modernes.*

- [x] **Trousseau de profils de déchiffrement** :
  - Mémorisation locale par jeu/fichier (`savedCryptoSpecs`) de l'algorithme, de la clé et du décalage d'en-tête validés dans `DecryptDialog`.
- [x] **Base communautaire offline de clés publiques** :
  - Dictionnaire intégré de clés publiques connues pour les jeux Unity ES3 / Unreal / Godot documentés par la communauté.
- [x] **Éditeur SQLite visuel (`.sqlite` / `.db`)** (`sqlite.rs` & `SqliteInspector.tsx`) :
  - Explorateur de tables, recherche et filtrage de lignes, édition de cellules avec validation de types et transaction atomique.
- [x] **Parseur XML structuré (`xml.rs`)** + **Checksums CRC32/Adler32/MD5/SHA-1/SHA-256 & BND4 `.sl2`/`.sl3`** (`binary.rs`).

---

## Phase 3 — Protection Active, Backups Épinglés & Diff Binaire
*Objectif : passer d'une sauvegarde manuelle à une protection continue et un diagnostic binaire de niveau expert.*

- [x] **Backups épinglés (« Coffre fort »)** :
  - Verrouillage/épinglage (`pinned.json` via `toggle_pin_backup`) afin d'exclure les backups importants de la rotation automatique.
- [x] **Comparateur Hexadécimal (Hex Diff)** :
  - Comparaison octet par octet entre le fichier binaire actif et n'importe quel backup (`diff_binary_with_backup`), avec saut direct d'offset et surlignage dans `HexInspector`.
- [x] **Détection des jeux en cours d'exécution & Miroir Cloud local** (`mirror_backup_to_cloud` / `running_game_hints`).

---

## Phase 4 — Galerie Médias & Souvenirs (« Media Vault » : Screenshots + Vidéos)
*Objectif : réunir captures d'écran, clips vidéo et sauvegardes au même endroit, sans dupliquer des gigaoctets sur le disque.*

- [x] **Indexation non-destructive (In-Place)** (`media.rs`) & **Dédoublonnage SHA-256** + **Miniatures optimisées** (`thumbnails.ts`).
- [x] **Détection automatique multi-sources** :
  - **Steam** (`760/remote/<appid>/screenshots` + miniatures natives), **NVIDIA App**, **Xbox Game Bar** (`Videos/Captures`, `Pictures/Screenshots`), **dossiers personnalisés** & import auto au focus.
- [x] **Vue groupée par jeu, Albums personnalisés, Favoris & Lecteur vidéo intégré** (`MediaVault.tsx`).
- [x] **Pont « Souvenir ↔ Backup »** :
  - Association temporelle automatique entre un screenshot/clip et le backup le plus proche dans la visionneuse plein écran.

---

## Phase 5 — Écosystème Launchers, Storefronts & Émulateurs
*Objectif : détecter 100 % de la ludothèque PC et rétro du joueur avec jaquette et launcher exacts.*

- [x] **Xbox PC / Microsoft Store (`SystemAppData/wgs`)** (`wgs.rs` & `games.rs`) :
  - Détection heuristique des packages UWP, lecture des index `container.<N>` pour afficher les vrais noms de sauvegardes dans l'éditeur, gestion explicite des droits EFS et preset Xbox dans le déchiffreur.
- [x] **Émulateurs PC** (RetroArch, Dolphin, PCSX2, PPSSPP, Ryujinx, Yuzu/Suyu).

---

## Phase 6 — Inspecteurs Métier par Moteur
*Objectif : offrir des éditeurs visuels sur mesure pour les moteurs les plus populaires.*

- [x] **Inspecteur Unreal Engine / Palworld (`UnrealGvasInspector`)**, **Unity Easy Save 3 (`.es3` / NRBF)**, **Godot (`.tres`/`.cfg`)** et **FromSoftware (`.sl2` / BND4)** (`EngineInspectors.tsx`).

---

## Phase 7 — Productivité & Personnalisation
*Objectif : rendre l'interface ultra-rapide et agréable même avec 200+ jeux et 50 000+ champs.*

- [x] **Palette de commandes globale (`Ctrl+K`)** (`CommandPalette.tsx`) :
  - Recherche instantanée de pages, actions rapides et jeux détectés (Éditer, Backup, Dossier).
- [x] **Historique Undo / Redo multi-niveaux (`Ctrl+Z` / `Ctrl+Y`)** dans `Editor.tsx` & plafond augmenté à **60 000 champs**.
- [x] **Favoris, Tags utilisateur & Jaquettes personnalisées** (`★`, étiquettes `100%`/`NG+`/`Moddé`, jaquettes locales sur `GameCard`).

---

## Phase 8 — Internationalisation, Robustesse & Mode Portable
*Objectif : préparer la qualité industrielle avant la sortie v1.0.*

- [x] **Mode Portable (`./SaveVaultData`)** détecté automatiquement à côté de l'exécutable.
- [x] **Codes d'erreur Rust structurés & traduits** (`AppError::Coded`), langues **FR / EN / ES / DE / PT-BR / JA / ZH** et fuzzing multi-formats (`fuzz_parseurs_sans_panique`, `fuzz_crypto_sans_panique`).

---

## Phase 9 — Release Majeure & Stabilité LTS (Version applicative maintenue en `v0.1.0`)
*Objectif : livraison grand public multiplateforme, fiable et documentée tout en conservant la version `0.1.0`.*

- [x] **Audit complet de sécurité des données** :
  - Revue exhaustive de `ensure_deletable` (blocage explicite `..`, dossiers système Windows et répertoires personnels), des permissions Tauri (`capabilities/default.json` : `core:default`, `dialog:default`), de la protection zip-slip (`enclosed_name`) et des écritures atomiques.
- [x] **Signature & Packaging multiplateforme** :
  - Workflow CI/CD automatisé (`.github/workflows/ci-release.yml`) pour Windows (NSIS/MSI), Linux (AppImage/`.deb`) et macOS (`.dmg`).
- [x] **Centre d'aide intégré, Onboarding & Documentation (`FONCTIONNEMENT_SAVEVAULT.md`)** :
  - Guide interactif au premier lancement (`OnboardingDialog`), carte Stabilité LTS & Sécurité dans Paramètres, et documentation complète.
