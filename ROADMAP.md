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
- [ ] **Compression Zstandard (`zstd`)** (détection magique `28 B5 2F FD`, UE5 / jeux récents).
- [x] **Nouveaux chiffrements pure Rust** :
  - [x] **DES / Triple-DES (3DES)** et **XTEA** + **ChaCha20** + **Rolling XOR**.
  - [ ] **Blowfish** et déchiffrement matériel spécifique EFS.
- [ ] **Checksums & Intégrité automatique** :
  - Détection, vérification et recalcul automatique après édition : **CRC32**, **Adler32**, **MD5**, **SHA-1**, **SHA-256** et **FromSoftware (`.sl2` / `.sl3`)**.

---

## Phase 2 — Trousseau Crypto, SQLite & Formats Structurés
*Objectif : ne plus jamais devoir ressaisir une clé et éditer les bases de données et formats modernes.*

- [x] **Trousseau de profils de déchiffrement** :
  - Mémorisation locale par jeu/fichier (`savedCryptoSpecs`) de l'algorithme, de la clé et du décalage d'en-tête validés dans `DecryptDialog`.
- [ ] **Base communautaire offline de clés publiques** :
  - Dictionnaire intégré de clés publiques connues pour les jeux Unity ES3 / Unreal / Godot documentés par la communauté.
- [ ] **Éditeur SQLite visuel (`.sqlite` / `.db`)** :
  - Explorateur de tables, recherche et filtrage de lignes, édition de cellules avec validation de types et transaction atomique.
- [ ] **Nouveaux parseurs structurés (`editor.rs`)** :
  - **XML**, **TOML**, **YAML**, **MessagePack** et **BSON** ; propriétés UE5 avancées complètes.

---

## Phase 3 — Protection Active, Backups Épinglés & Diff Binaire
*Objectif : passer d'une sauvegarde manuelle à une protection continue et un diagnostic binaire de niveau expert.*

- [x] **Backups épinglés (« Coffre fort »)** :
  - Verrouillage/épinglage (`pinned.json` via `toggle_pin_backup`) afin d'exclure les backups importants de la rotation automatique.
- [x] **Comparateur Hexadécimal (Hex Diff)** :
  - Comparaison octet par octet entre le fichier binaire actif et n'importe quel backup (`diff_binary_with_backup`), avec saut direct d'offset et surlignage dans `HexInspector`.
- [ ] **Surveillance temps réel (`notify`)**, détection des processus de jeux actifs et miroir Cloud local.

---

## Phase 4 — Galerie Médias & Souvenirs (« Media Vault » : Screenshots + Vidéos)
*Objectif : réunir captures d'écran, clips vidéo et sauvegardes au même endroit, sans dupliquer des gigaoctets sur le disque.*

- [x] **Indexation non-destructive (In-Place)** (`media.rs`) :
  - Indexation sans copie des images (`.png/.jpg/.jpeg/.webp/.bmp/.gif/.avif`) et vidéos (`.mp4/.mkv/.webm/.mov/.avi/.m4v`).
- [x] **Détection automatique multi-sources** :
  - **Steam** (`760/remote/<appid>/screenshots`), **NVIDIA App**, **Xbox Game Bar** (`Videos/Captures`, `Pictures/Screenshots`) et **dossiers personnalisés**.
- [x] **Vue groupée par jeu & Lecteur vidéo intégré** (`MediaVault.tsx`) :
  - Grille par album de jeu → clic sur un jeu pour afficher toutes ses photos & clips vidéo, avec lecteur HTML5 `<video controls>` + lecteur externe et raccourcis clavier.
- [ ] **Pont « Souvenir ↔ Backup »** :
  - Association temporelle automatique entre un screenshot/clip et le backup le plus proche.

---

## Phase 5 — Écosystème Launchers, Storefronts & Émulateurs
*Objectif : détecter 100 % de la ludothèque PC et rétro du joueur avec jaquette et launcher exacts.*

- [x] **Xbox PC / Microsoft Store (`SystemAppData/wgs`)** (`wgs.rs` & `games.rs`) :
  - Détection heuristique des packages UWP, lecture des index `container.<N>` pour afficher les vrais noms de sauvegardes dans l'éditeur, gestion explicite des droits EFS et preset Xbox dans le déchiffreur.
- [ ] **Manifestes complets GOG Galaxy / Ubisoft / EA / Battle.net / itch.io** & **Émulateurs** (PCSX2, Dolphin, RPCS3, Switch, RetroArch).

---

## Phase 6 — Inspecteurs Métier par Moteur
*Objectif : offrir des éditeurs visuels sur mesure pour les moteurs les plus populaires.*

- [ ] **Inspecteur Unreal Engine / Palworld**, **Unity Easy Save 3 (`.es3`)**, **Godot (`.tres`/`.cfg`)** et **FromSoftware (`.sl2`)**.

---

## Phase 7 — Productivité & Personnalisation
*Objectif : rendre l'interface ultra-rapide et agréable même avec 200+ jeux et 50 000+ champs.*

- [x] **Palette de commandes globale (`Ctrl+K`)** (`CommandPalette.tsx`) :
  - Recherche instantanée de pages, actions rapides et jeux détectés (Éditer, Backup, Dossier).
- [x] **Historique Undo / Redo multi-niveaux (`Ctrl+Z` / `Ctrl+Y`)** dans `Editor.tsx`.
- [x] **Favoris** (`★` sur les cartes de jeux + filtre « Favoris » dans *Mes jeux*).
- [ ] **Virtualisation des listes 50 000+ champs**, jaquettes locales et tags utilisateur.

---

## Phase 8 — Internationalisation, Robustesse & Mode Portable
*Objectif : préparer la qualité industrielle avant la sortie v1.0.*

- [ ] **Codes d'erreur Rust structurés & traduits** (`AppError`), langues **DE / PT-BR / JA / ZH**, fuzzing & **Mode Portable (`./SaveVaultData`)**.

---

## Phase 9 — v1.0 : Release Majeure & Stabilité LTS
*Objectif : livraison grand public multiplateforme, fiable et documentée.*

- [ ] **Audit complet de sécurité des données** :
  - Revue exhaustive de `ensure_deletable`, des permissions Tauri (`capabilities`), de la protection zip-slip et de la gestion des verrous fichiers.
- [ ] **Signature & Packaging multiplateforme** :
  - Installeurs signés **Windows (NSIS / MSI)**, **Linux (AppImage / `.deb`)** et **macOS (`.dmg`)** via CI/CD automatisée.
- [ ] **Centre d'aide intégré & Onboarding** :
  - Guide interactif au premier lancement (détection, sécurité des backups, utilisation du Studio de déchiffrement et du Scanner binaire).
