# AGENTS.md — Règles du projet SaveVault

Ce fichier s'adresse à tout agent (ou développeur) qui modifie le projet. **Lis-le en entier avant de toucher au code**, puis respecte-le. En cas de conflit avec une demande de l'utilisateur, applique la demande mais signale la règle enfreinte.

## 1. Le projet en deux phrases

SaveVault est une application de bureau (**Tauri 2 + React + TypeScript + Tailwind**, backend **Rust**) qui détecte les sauvegardes de jeux PC, les **sauvegarde / restaure / importe**, et permet de **modifier** leur contenu (JSON, INI, binaire). L'interface existe en **français, anglais, espagnol**, en **mode clair / sombre / système** avec **6 couleurs d'accent**.

Règle de priorité de tout le projet : **on ne doit jamais perdre ni corrompre la sauvegarde d'un joueur.** Une sauvegarde peut représenter des centaines d'heures de jeu.

## 2. Commandes

```bash
npm install
npm run dev                     # interface seule dans le navigateur, données de démonstration
npm run tauri dev               # application complète
npx tsc --noEmit                # types (doit passer sans erreur)
npm run build                   # tsc + build Vite
cd src-tauri && cargo test      # tests Rust (détection des jeux : src-tauri/src/games.rs)
```

Sous Linux, `cargo test` dans `src-tauri` exige les dépendances système de Tauri (`libwebkit2gtk-4.1-dev`…). Les tests de `games.rs` n'utilisent pas Tauri : au besoin, copie `games.rs` + `known_games.json` dans une caisse minimale (serde, serde_json, dirs, walkdir, thiserror).

## 3. Carte du code

| Chemin | Rôle |
|---|---|
| `src-tauri/src/games.rs` | Détection des jeux (base connue, dossiers perso, heuristique). **Voir §6.** |
| `src-tauri/known_games.json` | Base des jeux connus, embarquée à la compilation |
| `src-tauri/src/backup.rs` | Backup zip, restauration, import, échange de dossier par renommage |
| `src-tauri/src/editor.rs` | Lecture/écriture JSON, INI, binaire ; comparaison avec un backup |
| `src-tauri/src/codec.rs` | Couches gzip / zlib / base64 / LZString, ré-encodage à l'identique |
| `src-tauri/src/binary.rs` | Scanner de valeurs binaires (i32, i64, f32, f64) |
| `src-tauri/src/error.rs` | `AppError`, `Result`, helper `msg()` |
| `src-tauri/src/lib.rs` | Commandes Tauri (toutes via `blocking()` = `spawn_blocking`) |
| `src/lib/api.ts` | Types partagés + appels `invoke` + **données de démo** (mode navigateur) |
| `src/lib/store.tsx` | État global (jeux, réglages, scan, backup) — `useApp()` |
| `src/lib/i18n.tsx` | Traductions FR/EN/ES, pluriels, formatage. **Voir §7.** |
| `src/lib/theme.tsx` | Mode + palettes d'accent. **Voir §8.** |
| `src/lib/utils.ts` | `cn`, `hashString`, `errMsg` uniquement |
| `src/index.css`, `tailwind.config.js` | Variables de thème et jetons Tailwind |
| `src/pages/*` | Dashboard, Games, Editor, SettingsPage |
| `src/components/*` | Sidebar, GameCard (+ `Cover`), BackupsDialog, ImportDialog, `editor/*`, `ui/*` |

## 4. Règles de sécurité des sauvegardes (non négociables)

1. **Aucune écriture dans un dossier de sauvegarde sans backup préalable.** Le remplacement d'un dossier (restaurer, importer) passe uniquement par `replace_with` dans `backup.rs` : préparation à côté (`.savevault_tmp`), backup `avant-remplacement`, échange par renommages, retour arrière si le dernier renommage échoue. Ne contourne jamais cette fonction.
2. **Écritures de fichiers atomiques** (fichier temporaire puis renommage) et `.savevault.bak` côté éditeur. Un backup est écrit en `.part` puis renommé : jamais d'archive à moitié écrite.
3. **Protection zip-slip** : tout chemin d'archive passe par `enclosed_name()` ; un chemin dangereux refuse tout l'import.
4. **Confirmation en deux temps** pour toute action destructrice dans l'UI (restaurer : bouton « Confirmer / Annuler »). Ne jamais supprimer un backup ou écraser une sauvegarde en un clic.
5. **Ne change pas la valeur de `save_path` d'un jeu déjà détecté.** C'est le dossier remplacé en bloc par « restaurer » et « importer », et les anciens backups en dépendent. Si tu dois le changer, écris-le noir sur blanc dans ta réponse : les anciens backups deviennent incohérents.
6. **Le `game_id` (`slugify(nom)`) identifie les backups.** Ne renomme pas un jeu connu existant sans raison ; un nouveau nom = un nouvel historique de backups.
7. Les libellés de backup écrits dans le nom de fichier (`manuel`, `avant-edition`, `avant-remplacement`) sont des **identifiants stables**. Si tu en crées un, ajoute-le à `backupLabel()` (`i18n.tsx`) et aux trois dictionnaires (`label.*`).
8. Aucun appel réseau n'existe aujourd'hui. N'en ajoute pas sans demande explicite de l'utilisateur.

## 5. Règles Rust

- Toute opération disque dans une commande Tauri passe par `blocking(move || …)` : jamais de E/S bloquantes sur le thread principal.
- Erreurs : `AppError` / `msg("…")`. Les messages sont **en français** (limite connue : ils ne suivent pas la langue choisie). Ne mélange pas les langues dans un même message ; un jour ils devront devenir des codes d'erreur.
- N'ajoute pas de `unwrap()` / `expect()` sur des données venant du disque ou de l'utilisateur (autorisés dans les tests). Il en reste deux dans l'existant : `backup.rs` (`info_from_path`, nom d'un fichier listé par `read_dir`) et le lancement de l'application ; ne t'en sers pas comme modèle.
- Toute nouvelle commande : la déclarer dans `generate_handler!` (`lib.rs`), typer sa signature dans `api.ts`, et **ajouter une entrée dans la table de démo** de `api.ts` (sinon `npm run dev` casse).
- `walkdir` sans suivre les liens symboliques ; profondeur et nombre d'entrées toujours bornés.
- Commentaires en français, qui expliquent le **pourquoi** (pas ce que fait la ligne).

## 6. Règles de détection des jeux (`games.rs`)

### Principe
Le premier qui « réclame » un dossier gagne, les suivants l'ignorent (`claimed` / `overlaps`) :

1. **Base connue** (`known_games.json`) → `source: "known"`
2. **Dossiers ajoutés à la main** → `"custom"`
3. **Heuristique** → `"heuristic"`

### Racines scannées par l'heuristique
| Racine | Signaux acceptés | `descend` | Remarque |
|---|---|---|---|
| `Documents/My Games`, `Saved Games` | forts + faibles | non | racines **historiques** : le chemin reste le dossier du jeu |
| `AppData/LocalLow` | forts + faibles | non | les enfants directs sont des **studios** (`force_container`) |
| `Documents`, `Documents publics` | **forts seulement** (faibles chez un éditeur reconnu) | oui | très bruité : Office, Visual Studio, projets… |
| `AppData/Roaming`, `AppData/Local` | **forts seulement**, profondeur 2, liste d'exclusion | oui | mode strict |

- **Signal fort** : extension de sauvegarde sans ambiguïté (`.sav`, `.sl2`, `.rsav`…), fichier générique dont le nom contient « save » ou « slot », sous-dossier `SAVEDATA` / `Saves` / `SaveGames`…, dossier au format **identifiant Steam** (`7656119…`, 17 chiffres) ou GUID.
- **Signal faible** : `.dat`, `.bin`, dossier `Profiles` / `Players`, identifiant numérique. Jamais accepté seul dans un dossier « bruité ».
- **`descend`** : si un seul sous-dossier contient les sauvegardes (`SAVEDATA`, identifiant Steam), `save_path` pointe dessus (ex. `Documents\Marvel's Spider-Man Remastered\<steamid>`), le **nom** du jeu restant celui du dossier parent. S'il y en a plusieurs (deux comptes Steam), `save_path` = dossier du jeu.
- **Dossier d'éditeur** (`KoeiTecmo`, `Rockstar Games`, `Capcom`…) : ce n'est jamais un jeu, ses sous-dossiers le sont. Liste `PUBLISHERS` **et** règle structurelle (≥ 2 sous-dossiers contenant des sauvegardes ⇒ dossier d'éditeur).
- Les dossiers structurels (`SAVEDATA`, identifiants Steam) ne sont jamais des jeux.
- Les liens symboliques et jonctions sont ignorés ; `DIR_BUDGET` borne le nombre de lectures.

### Ajouter un jeu connu
Ajoute une entrée à `known_games.json` :

```json
{ "name": "Nom affiché", "paths": ["{Documents}/Editeur/Jeu/SAVEDATA", "{Documents}/Editeur/Jeu"] }
```

- Jetons : `{Documents}`, `{PublicDocuments}`, `{AppData}` (Roaming), `{LocalAppData}`, `{LocalLow}`, `{SavedGames}`, `{Home}`.
- Le **premier** chemin qui existe et contient des fichiers gagne : mets le plus précis en premier.
- `*` = un sous-dossier quelconque (identifiant Steam). Un seul résultat → utilisé ; plusieurs → le dossier parent.
- `"each": true` = chaque sous-dossier de `paths` est un jeu (dossier d'éditeur), nommé d'après le dossier.
- Utilise le **vrai** nom du jeu. N'invente pas un chemin dont tu n'es pas sûr : signale-le à l'utilisateur.

### Toute modification de la détection exige
1. Un **test** dans `games.rs` qui reproduit le cas (faux profil dans un dossier temporaire, `Fixture`), y compris un test « ce n'est **pas** un jeu » pour les faux positifs.
2. `cargo test` vert.
3. Si tu touches à une règle, vérifie qu'un test échoue quand tu la casses volontairement (sinon le test ne protège rien).

Cas réels à ne jamais régresser : `Documents\Marvel's Spider-Man Remastered\<steamid>`, `Documents\KoeiTecmo\Attack on Titan2_AOT2\SAVEDATA`, `Documents\KoeiTecmo\FAIRY TAIL 2`.

## 7. Règles de traduction (`src/lib/i18n.tsx`)

- **Aucune chaîne visible en dur** dans un composant, un toast, un `aria-label`, un `title`, un `placeholder`. Tout passe par `t("clé")`.
- Le dictionnaire `fr` est la référence ; `en` et `es` sont typés `Dict` : **une clé manquante dans une langue fait échouer `tsc`**. Ajoute toujours la clé aux trois.
- Dans un composant : `const { t } = useI18n()`. Hors composant (store, callbacks) : `tr("clé")`. Dans un `useEffect` / `useCallback` qui charge des données, utilise `tr` pour ne pas relancer le chargement à chaque changement de langue.
- **Pluriels** : deux clés `clé.one` / `clé.other` et `t("clé", { count })`. Interdit : `"fichier" + (n > 1 ? "s" : "")`.
- **Variables** : `{name}`, jamais de concaténation de morceaux traduits. Pour du texte avec du gras au milieu, découpe en clés (`scanner.help1` / `scanner.refine` / `scanner.help2`).
- Tailles, dates, « il y a 2 jours » : uniquement `formatBytes`, `timeAgo`, `formatDateTime`, `backupLabel` **importés de `i18n.tsx`** (pas de `utils.ts`).
- Les noms de langues (`Français`, `English`, `Español`) restent dans leur propre langue.
- Ajouter une langue : `Lang`, `LANGUAGES`, `LOCALES`, puis un dictionnaire complet. Traduis avec soin (ton naturel, pas de mot à mot), garde la même terminologie partout (ex. « backup » reste « backup »).

## 8. Règles de thème et de design

- **Jamais de couleur en dur** (`text-zinc-*`, `text-white`, `bg-white/…`, `bg-black/…`, `#hex`, `rgba()`) dans les composants. Utilise les jetons :

| Besoin | Jeton |
|---|---|
| Texte | `text-fg`, `text-fg-soft`, `text-fg-muted`, `text-fg-faint` |
| Bordures, voiles, survols | `border-ink/10`, `bg-ink/[0.06]`, `hover:bg-ink/[0.12]`, `divide-ink/5` |
| Fonds enfoncés / champs | `bg-well`, `bg-well-strong` |
| Fonds de page / cartes opaques | `bg-void`, `bg-surface`, `bg-surface-2` |
| Accent | `bg-accent`, `text-accent-soft`, `border-accent/50`, `to-accent-2`, `bg-accent-strong` |
| Effets | `shadow-glow`, `shadow-glow-lg`, classes `.glass`, `.glass-strong`, `.field-input` |

- `ink` = blanc en sombre, encre en clair. Les jetons suivent **automatiquement** le mode et l'accent.
- **Couleurs d'état** (avertissement, erreur, succès) : jamais seules, toujours avec `dark:` (`text-rose-600 dark:text-rose-300/90`, `text-amber-800 dark:text-amber-200/90`) pour rester lisibles en clair.
- `text-white` n'est permis que **sur un fond d'accent** (bouton `primary`, pastille de couleur).
- Bouton principal : `<Button variant="primary">` (variantes : `primary`, `glass`, `ghost`, `danger`).
- Les visuels générés par le code (`Cover`) doivent lire `useTheme().resolved` et avoir une version claire et une version sombre.
- Ajouter une couleur d'accent : une entrée dans `PALETTES` (`theme.tsx`) avec les tons `dark` **et** `light`, plus `settings.accent.<id>` dans les trois dictionnaires. Le texte blanc du bouton `primary` doit rester lisible.
- Polices : Sora (titres, `font-display`) et Manrope (texte). Pas d'autre police.
- **Toute modification d'interface est vérifiée dans les DEUX modes** (clair et sombre) et au moins deux accents, avec une capture d'écran.

## 9. Règles d'interface et d'accessibilité

- Tout bouton qui n'a qu'une icône a un `aria-label` (traduit) et un `title`.
- Les animations respectent `prefers-reduced-motion` (`MotionConfig reducedMotion="user"` + règle CSS). Ne l'enlève pas.
- Focus clavier visible (`:focus-visible` défini dans `index.css`) : ne le masque pas.
- Layouts flexibles : les boutons d'une carte doivent pouvoir passer à la ligne (`flex-wrap`), pas déborder en français / espagnol (textes plus longs qu'en anglais).
- `localStorage` n'est utilisé que dans `store.tsx` (réglages), `theme.tsx` (apparence) et `i18n.tsx` (langue), toujours dans un `try/catch`. Ne l'utilise pas ailleurs.
- Toasts : `sonner`, message = ce qui s'est passé, description = le détail utile (chemin, cause). Les erreurs viennent de `errMsg(e)`.

## 10. Style de code

- TypeScript strict : pas de `any`, pas de `// @ts-ignore`. `npx tsc --noEmit` doit rester propre.
- Composants fonctionnels + hooks. Pas de nouvelle dépendance npm ou crate sans nécessité claire ; dis-le à l'utilisateur.
- Commentaires en français, sobres, orientés « pourquoi ».
- Une modification = un sujet. Ne réécris pas des fichiers entiers pour un détail, ne reformate pas ce que tu ne modifies pas.
- Garde le mode démo (`npm run dev`) fonctionnel.

## 11. Checklist avant de rendre un travail

- [ ] `npx tsc --noEmit` et `npm run build` passent
- [ ] `cargo test` passe (si `src-tauri` touché) ; nouveau test pour tout nouveau cas de détection
- [ ] Aucune chaîne en dur ; clés ajoutées en **fr, en, es** ; pluriels via `.one` / `.other`
- [ ] Aucune couleur en dur ; écran vérifié en **clair et sombre**
- [ ] Aucune règle de §4 enfreinte (backup avant écriture, `save_path` inchangé, confirmation des actions destructrices)
- [ ] README à jour si l'architecture, un réglage ou une commande change
- [ ] Tu as **lancé** ce que tu affirmes fonctionner ; ce que tu n'as pas pu tester est dit clairement (ex. « app native Tauri non lancée »)

## 12. Limites connues (ne pas « corriger » en silence)

- Les messages d'erreur du backend Rust sont en français quel que soit le réglage de langue.
- Les fichiers chiffrés ou propriétaires (ex. `.sl2` FromSoftware) se sauvegardent et se restaurent, mais ne s'éditent pas.
- La détection ne lit pas `Steam\userdata` ni le registre : un jeu dont les sauvegardes sont là ou dans un emplacement inhabituel s'ajoute avec « Ajouter un dossier ».
- La fenêtre native a un fond sombre au démarrage (`tauri.conf.json`) : un bref éclair sombre est possible en mode clair.
