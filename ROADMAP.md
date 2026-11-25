# ROADMAP — SaveVault (v0.2 → v1.0+)

Feuille de route technique et produit pour pousser **SaveVault** au maximum de ses capacités en détection, déchiffrement, sécurité des données et expérience utilisateur — tout en conservant les invariants du projet (**zéro télémétrie**, **écritures atomiques**, **backups systématiques**).

---

## État actuel (v0.1 — Acquis)
- Détection multi-sources (`known_games.json`, dossiers manuels, heuristique bornée) + manifestes locaux Steam/Epic + base Playnite.
- Coffre de backups zip atomiques, import/export global portable multi-PC, suppression complète ou ciblée avec sécurité anti-verrou.
- Éditeur multi-formats : JSON, INI, Unreal `GVAS` (UE4/UE5 + Palworld `PlZ`/`PlM`), Unity `NRBF` (simple & multi-blobs), Ren'Py, RPG Maker, Flash `.sol`, Registry `.reg`, Binaire (Scanner + Inspecteur Hex).
- Studio de déchiffrement universel pure Rust : AES (ECB/CBC/CTR/CFB), Unity ES3 (`PBKDF2-SHA1`), XOR, RC4, ROT, NOT, en-têtes personnalisés (`header_skip`), cryptanalyse auto + attaque par mot connu (Crib).
- Interface spatiale glassmorphism (FR/EN/ES, clair/sombre, 6 palettes d'accent, Bento Dashboard & Settings Hub).

---

## Phase 1 — Déchiffrement avancé & Moteurs modernes (v0.2)

### 1.1 Algorithmes & Compression manquants
- [ ] **Compression moderne** : support natif **LZ4** (très utilisé dans Unity/Unreal récents) et **Zstandard (`zstd`)** dans `codec.rs` et `crypto.rs` (détection magique `0x28 B5 2F FD` / `0x04 22 4D 18`).
- [ ] **Chiffrements supplémentaires en pure Rust** :
  - **DES / Triple-DES (3DES)** et **Blowfish** (jeux anciens / moteurs japonais / Koei Tecmo).
  - **TEA / XTEA** et **ChaCha20** (moteurs indés C++/Rust/Unity récents).
  - **Rolling / Position-dependent XOR** (clé XOR dépendant de l'index ou d'une graine LCG).
- [ ] **Calcul et réparation automatique de Checksums** :
  - Détection & recalcul après édition des checksums courants dans l'en-tête ou le pied de fichier : **CRC32**, **Adler32**, **MD5**, **SHA-1**, **SHA-256**, et checksum MD5 interne des sauvegardes **FromSoftware (`.sl2` / `.sl3`)**.

### 1.2 Profils de déchiffrement & Formats structurés
- [ ] **Trousseau de profils de déchiffrement local** : mémoriser (sur demande de l'utilisateur, chiffré localement ou par profil `game_id`) la méthode/clé validée pour ne pas la ressaisir à chaque ouverture de fichier.
- [ ] **Base de clés publiques communautaires intégrée (offline)** : préréglages intégrés en 1 clic pour les jeux connus qui utilisent une clé publique documentée (ex. certains titres Unity ES3 / Unreal / Godot).
- [ ] **Éditeur SQLite intégré (`.sqlite` / `.db`)** : inspecteur de tables, recherche et édition de cellules avec transaction atomique + backup préalable (utilisé par de nombreux jeux de stratégie, RPG et indés).
- [ ] **Formats structurés supplémentaires** : **XML** / **TOML** / **YAML** / **MessagePack** / **BSON**.
- [ ] **GVAS UE5 avancé** : support des propriétés UE5 complexes (`InstancedStruct`, `GameplayTagContainer`, `SoftObjectPath`, structs imbriquées arbitraires) pour réduire au maximum les lectures partielles.

---

## Phase 2 — Automatisation, Protection active & Sync locale (v0.3)

### 2.1 Auto-Backup intelligent en arrière-plan
- [ ] **Surveillance temps réel des dossiers de sauvegarde** (via `notify` côté Rust) : création automatique d'un backup `auto` quand un jeu modifie sa sauvegarde (avec anti-rebond configurable, ex. toutes les 10 minutes max ou à la fermeture du jeu).
- [ ] **Détection de jeu en cours d'exécution** : avertissement visuel en direct dans l'Éditeur / carte de jeu si le processus du jeu tourne encore (évite les conflits de sauvegarde et les verrous Windows).
- [ ] **Stratégie de rétention avancée** : épingler (« Protéger ») certains backups clés (ex. fin de chapitre, avant NG+) pour qu'ils ne soient jamais purgés par la rotation automatique.

### 2.2 Comparaison & Migration avancée
- [ ] **Comparateur Hexadécimal (Hex Diff)** : comparer deux fichiers binaires côte à côte (ou un fichier avec un backup) avec mise en évidence des octets modifiés — indispensable pour les formats propriétaires comme `.dat` ou `.sl2`.
- [ ] **Sync dossier externe (Cloud local)** : dossier miroir configurable vers OneDrive, Dropbox, Google Drive local ou disque externe/NAS, déclenché à la création d'un backup (100 % hors-ligne, zéro API propriétaire).

---

## Phase 3 — Écosystème Launchers, Émulateurs & Inspecteurs dédiés (v0.4)

### 3.1 Détection étendue des launchers & plateformes
- [ ] **Nouveaux manifestes locaux** : détection automatique des bibliothèques installées **GOG Galaxy** (`galaxy-2.0.db`), **Ubisoft Connect**, **EA App**, **Battle.net**, **itch.io**, et **Xbox / WindowsApps (`wgs`)** avec résolution automatique des noms de jeux depuis les métadonnées locales.
- [ ] **Support des Émulateurs** : détection dédiée des cartes mémoire / dossiers de sauvegarde **PCSX2**, **Dolphin**, **RPCS3**, **Yuzu / Ryujinx / Eden**, **Cemu**, **RetroArch** avec profils de chemins préconfigurés.

### 3.2 Inspecteurs métier par moteur
- [ ] **Inspecteur Unreal Engine (`GVAS`)** : vue dédiée inventaire / stats joueur / world flags avec décodage des structures spécifiques (ex. *Palworld* Pals & Base).
- [ ] **Inspecteur Unity Easy Save 3 (`.es3`)** : parsing natif du schéma `{ "__type": "...", "value": ... }` pour masquer la plomberie ES3 et permettre l'ajout typé de clés.
- [ ] **Inspecteur FromSoftware** : affichage des slots de personnages dans les `.sl2` et outils dédiés de copie/transfert de personnage entre slots.

---

## Phase 4 — Ergonomie, Performance & Polish v1.0

### 4.1 Productivité & UX
- [ ] **Palette de commandes globale (`Ctrl+K`)** : recherche instantanée de jeux, lancement de backup en 1 frappe, ouverture d'un fichier dans l'éditeur ou déclenchement du déchiffreur.
- [ ] **Virtualisation des listes d'éditeur** : rendu virtualisé (`@tanstack/react-virtual` ou équivalent léger) pour manipuler **50 000+ champs** sans latence ni troncature à 30 000 champs.
- [ ] **Undo / Redo multi-niveaux (`Ctrl+Z` / `Ctrl+Y`)** dans tous les onglets de l'éditeur (Champs, Actions rapides, RPG Maker, Texte brut).
- [ ] **Gestionnaire de conflits & aperçu de jaquettes personnalisées** : possibilité pour l'utilisateur d'assigner manuellement un Steam App ID ou une image locale sur n'importe quelle carte de jeu.

### 4.2 Qualité, I18n & Distribution
- [ ] **Codes d'erreur structurés Rust → Frontend** : remplacer les messages texte français bruts (`AppError::Msg`) par des codes typés traduits dynamiquement dans la langue de l'utilisateur (`FR`, `EN`, `ES`, + ajout `DE`, `PT-BR`, `JA`, `ZH`).
- [ ] **Couverture de tests automatisés** : tests d'intégration Tauri, fuzzing léger des parseurs binaires (`gvas`, `nrbf`, `renpy`, `crypto`), et CI GitHub Actions multi-OS (Windows, Linux, macOS).
- [ ] **Packaging & Mises à jour** : installeur Windows signé, mode portable (`SaveVaultPortable` stockant ses backups à côté de l'exécutable sur clé USB).
