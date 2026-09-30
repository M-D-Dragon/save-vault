import { createContext, useCallback, useContext, useMemo, useState, type ReactNode } from "react";

export type Lang = "fr" | "en" | "es";

/** Noms affichés dans leur propre langue (ils ne se traduisent pas). */
export const LANGUAGES: { id: Lang; label: string; flag: string }[] = [
  { id: "fr", label: "Français", flag: "🇫🇷" },
  { id: "en", label: "English", flag: "🇬🇧" },
  { id: "es", label: "Español", flag: "🇪🇸" },
];

const LOCALES: Record<Lang, string> = { fr: "fr-FR", en: "en-US", es: "es-ES" };

/* -------------------------------------------------------------------------- */
/*  Dictionnaires. Le français est la référence : les autres langues doivent   */
/*  fournir exactement les mêmes clés (vérifié à la compilation).              */
/*  Pluriels : clé.one / clé.other, choisis via t("clé", { count }).           */
/* -------------------------------------------------------------------------- */

const fr = {
  "common.backup": "Backup",
  "common.cancel": "Annuler",
  "common.confirm": "Confirmer",
  "common.close": "Fermer",
  "common.loading": "Chargement…",
  "common.unexpectedError": "Une erreur inattendue est survenue.",
  "common.never": "jamais",
  "common.justNow": "à l'instant",

  "units.b": "o",
  "units.kb": "Ko",
  "units.mb": "Mo",
  "units.gb": "Go",

  "nav.dashboard": "Dashboard",
  "nav.games": "Mes Jeux",
  "nav.editor": "Éditeur",
  "nav.settings": "Paramètres",
  "nav.aria": "Navigation principale",

  "sidebar.scanning": "Analyse en cours…",
  "sidebar.detected.one": "{count} jeu détecté",
  "sidebar.detected.other": "{count} jeux détectés",
  "sidebar.toLight": "Passer en mode clair",
  "sidebar.toDark": "Passer en mode sombre",
  "sidebar.language": "Langue",

  "dash.title": "Bon retour",
  "dash.subtitle": "Sauvegardez avant de jouer, modifiez après.",
  "dash.subtitleScanning": "Recherche de vos jeux…",
  "dash.lastPlayed": "Dernière partie · {when}",
  "dash.makeBackup": "Faire un backup",
  "dash.openEditor": "Ouvrir dans l'éditeur",
  "dash.emptyTitle": "Aucun jeu pour l'instant",
  "dash.emptyBody": "Ajoutez le dossier de sauvegarde d'un jeu depuis « Mes Jeux » pour le suivre ici.",
  "dash.goGames": "Aller à Mes Jeux",
  "dash.statGames": "Jeux suivis",
  "dash.statSize": "Espace occupé par les sauvegardes",
  "dash.statEditable": "Fichiers modifiables",
  "dash.recent": "Modifiés récemment",
  "dash.seeAll": "Tout voir",
  "dash.modifiedMeta": "{size} · modifié {when}",

  "games.title": "Mes Jeux",
  "games.subtitle": "Les dossiers de sauvegarde trouvés sur ce PC.",
  "games.search": "Rechercher un jeu",
  "games.addFolder": "Ajouter un dossier",
  "games.rescan": "Relancer l'analyse",
  "games.alreadyTracked": "Ce dossier est déjà suivi.",
  "games.addFailed": "Ajout impossible",
  "games.none": "Aucun jeu détecté",
  "games.noResult": "Aucun résultat",
  "games.noneBody": "Ajoutez le dossier de sauvegarde d'un jeu pour commencer à le suivre.",
  "games.noResultBody": "Essayez un autre nom.",

  "card.source.known": "Jeu reconnu",
  "card.source.heuristic": "Détecté automatiquement",
  "card.source.custom": "Dossier perso",
  "card.meta.one": "{count} fichier · {size} · modifié {when}",
  "card.meta.other": "{count} fichiers · {size} · modifié {when}",
  "card.backupBusy": "Backup…",
  "card.import": "Importer",
  "card.importTitle": "Importer une sauvegarde",
  "card.edit": "Éditer",
  "card.editDisabled": "Aucun fichier .json ou .ini éditable",
  "card.editOpen": "Ouvrir dans l'éditeur",
  "card.history": "Historique des backups",

  "backups.title": "Backups · {name}",
  "backups.desc": "Restaurer remplace la sauvegarde actuelle. Son état est d'abord archivé.",
  "backups.empty": "Aucun backup pour ce jeu. Utilisez « Backup » sur sa carte pour en créer un.",
  "backups.restore": "Restaurer",
  "backups.delete": "Supprimer ce backup",
  "backups.readFailed": "Lecture des backups impossible",
  "backups.restored": "Sauvegarde restaurée",
  "backups.restoredDesc": "{name} · l'état précédent a été sauvegardé",
  "backups.restoreFailed": "Restauration impossible",
  "backups.deleted": "Backup supprimé",
  "backups.deleteFailed": "Suppression impossible",
  "card.delete": "Supprimer la sauvegarde",
  "card.missing": "Sauvegarde supprimée",
  "card.missingBody": "Aucun fichier sur ce PC. Restaurez un backup depuis l'historique, ou importez une sauvegarde.",
  "card.backupMissing": "Rien à sauvegarder : la sauvegarde n'existe plus",
  "delete.title": "Supprimer la sauvegarde · {name}",
  "delete.desc": "Le dossier de sauvegarde complet de ce jeu sera supprimé de votre PC.",
  "delete.summary.one": "{count} fichier ({size}) sera supprimé :",
  "delete.summary.other": "{count} fichiers ({size}) seront supprimés :",
  "delete.closeGame": "Fermez le jeu avant de continuer, sinon la suppression peut échouer.",
  "delete.backupFirst": "Créer un backup avant de supprimer",
  "delete.backupFirstHint": "Recommandé : vous pourrez tout restaurer depuis l'historique du jeu.",
  "delete.noBackupWarn": "Sans backup, cette suppression est définitive : impossible de revenir en arrière.",
  "delete.action": "Supprimer",
  "delete.actionForever": "Supprimer définitivement",
  "delete.running": "Suppression…",
  "delete.done": "Sauvegarde supprimée",
  "delete.doneBackup": "{name} · backup créé, restaurable depuis l'historique",
  "delete.doneForever": "{name} · supprimée définitivement",
  "delete.failed": "Suppression impossible",
  "label.beforeDelete": "avant suppression",
  "backups.deleteAll": "Tout supprimer",
  "backups.deleteAllAsk.one": "Supprimer le seul backup de ce jeu ?",
  "backups.deleteAllAsk.other": "Supprimer les {count} backups de ce jeu ?",
  "backups.deleteAllDone": "Tous les backups ont été supprimés",
  "label.manual": "manuel",
  "label.beforeEdit": "avant édition",
  "label.beforeReplace": "avant remplacement",

  "import.title": "Importer une sauvegarde · {name}",
  "import.desc": "Choisissez ce que vous avez téléchargé. Fermez le jeu avant d'importer.",
  "import.zip": "Archive .zip",
  "import.folder": "Dossier",
  "import.file": "Fichier seul",
  "import.pickFailed": "Sélection impossible",
  "import.done": "Sauvegarde importée",
  "import.doneDesc": "{name} · l'ancienne version est dans vos backups",
  "import.failed": "Import impossible",
  "import.note": "Un backup de la sauvegarde actuelle est créé automatiquement avant le remplacement.",
  "import.running": "Import en cours…",

  "toast.scanFailed": "Analyse impossible",
  "toast.backupCreated": "Backup créé",
  "toast.backupFailed": "Backup impossible",

  "settings.title": "Paramètres",
  "settings.subtitle": "Vos réglages sont enregistrés sur cet ordinateur.",
  "settings.appearance": "Apparence",
  "settings.appearanceDesc": "Choisissez la langue, le mode et la couleur d'accent.",
  "settings.language": "Langue",
  "settings.mode": "Mode",
  "settings.mode.system": "Système",
  "settings.mode.dark": "Sombre",
  "settings.mode.light": "Clair",
  "settings.accent": "Couleur d'accent",
  "settings.accent.violet": "Violet",
  "settings.accent.blue": "Bleu",
  "settings.accent.emerald": "Émeraude",
  "settings.accent.rose": "Rose",
  "settings.accent.amber": "Ambre",
  "settings.accent.fuchsia": "Fuchsia",
  "settings.backupBefore": "Backup avant chaque modification",
  "settings.backupBeforeDesc": "Crée une archive de la sauvegarde avant d'écrire dans un fichier depuis l'éditeur.",
  "settings.backupBeforeAria": "Backup avant modification",
  "settings.keep": "Backups conservés par jeu",
  "settings.keepDesc": "Les plus anciens sont supprimés automatiquement.",
  "settings.unlimited": "Illimité",
  "settings.customFolders": "Dossiers ajoutés manuellement",
  "settings.customNone": "Aucun. Ajoutez-en depuis « Mes Jeux ».",
  "settings.unfollow": "Ne plus suivre ce dossier",
  "settings.location": "Emplacement des backups",

  "editor.title": "Éditeur",
  "editor.pickSubtitle": "Choisissez un jeu, ou ouvrez directement un fichier de sauvegarde.",
  "editor.openFile": "Ouvrir un fichier…",
  "editor.formats":
    "Formats reconnus automatiquement : JSON et INI, même compressés (gzip, zlib) ou encodés (base64, RPG Maker). Les autres fichiers s'ouvrent dans le scanner de valeurs.",
  "editor.filesEditable.one": "{count} fichier éditable",
  "editor.filesEditable.other": "{count} fichiers éditables",
  "editor.rootValue": "(valeur racine)",
  "editor.general": "Général",
  "editor.changeGame": "Changer de jeu",
  "editor.closeFile": "Fermer le fichier",
  "editor.searchPh": "Chercher un nom ou une valeur",
  "editor.searchAria": "Chercher un champ ou une valeur",
  "editor.noEditable": "Aucun fichier éditable.",
  "editor.selectLeft": "Sélectionnez un fichier à gauche.",
  "editor.tabScanner": "Scanner de valeurs",
  "editor.tabFields": "Champs",
  "editor.tabChanges": "Changements",
  "editor.layersTitle": "Couches détectées puis format",
  "editor.reload": "Recharger depuis le disque",
  "editor.warnClose": "Fermez le jeu avant d'enregistrer.",
  "editor.warnIni": "Les commentaires d'un fichier INI ne sont pas conservés.",
  "editor.warnTruncated": "Fichier volumineux : seuls les 3000 premiers champs sont affichés.",
  "editor.keyValues": "Valeurs clés",
  "editor.noMatch": "Aucun champ ne correspond à la recherche.",
  "editor.noChanges": "Aucune modification",
  "editor.pending.one": "{count} modification en attente",
  "editor.pending.other": "{count} modifications en attente",
  "editor.undo": "Annuler",
  "editor.saveAs": "Enregistrer sous…",
  "editor.saveAsTitle": "Enregistrer une copie sans toucher à l'original",
  "editor.save": "Enregistrer",
  "editor.saving": "Enregistrement…",
  "editor.unreadable": "Fichier illisible",
  "editor.readFailed": "Lecture impossible",
  "editor.openFailed": "Ouverture impossible",
  "editor.copySaved": "Copie enregistrée",
  "editor.saved": "Sauvegarde modifiée",
  "editor.savedDesc.one": "{count} valeur écrite dans {file}",
  "editor.savedDesc.other": "{count} valeurs écrites dans {file}",
  "editor.saveFailed": "Enregistrement impossible",
  "editor.compareFailed": "Comparaison impossible",
  "editor.snapshotTaken": "Instantané pris",
  "editor.snapshotDesc": "Jouez, sauvegardez, puis cliquez sur Recharger.",

  "field.modified": "modifié",
  "field.reset": "Rétablir la valeur d'origine",

  "changes.pending": "En attente d'enregistrement",
  "changes.revertAll": "Tout annuler",
  "changes.none": "Aucune modification en cours.",
  "changes.revertOne": "Annuler cette modification",
  "changes.snapTitle": "Avant / après une partie",
  "changes.snapDesc":
    "Prenez un instantané, jouez, sauvegardez dans le jeu, puis rechargez : les valeurs qui ont bougé apparaissent ici.",
  "changes.snapshot": "Instantané",
  "changes.snapshotNew": "Nouvel instantané",
  "changes.reload": "Recharger",
  "changes.snapEmpty": "Aucune différence depuis l'instantané (rechargez après avoir joué).",
  "changes.compare": "Comparer avec un backup",
  "changes.pickBackup": "Choisir un backup…",
  "changes.pickBackupAria": "Choisir un backup",
  "changes.comparing": "Comparaison…",
  "changes.compareEmpty": "Aucune différence avec ce backup.",

  "scanner.kind.i32": "Entier 32 bits",
  "scanner.kind.i64": "Entier 64 bits",
  "scanner.kind.f32": "Décimal 32 bits",
  "scanner.kind.f64": "Décimal 64 bits",
  "scanner.help1":
    "Ce fichier est binaire : il n'a pas de noms de champs. Cherchez la valeur que vous voyez en jeu (ex. votre or), changez-la en jeu, sauvegardez, cliquez « Recharger », puis ",
  "scanner.refine": "Affiner",
  "scanner.help2": " avec la nouvelle valeur. Il reste alors le bon emplacement.",
  "scanner.valuePh": "Valeur à chercher",
  "scanner.newScan": "Nouveau scan",
  "scanner.noResult": "Aucun résultat.",
  "scanner.results.one": "{count} résultat",
  "scanner.results.other": "{count} résultats",
  "scanner.truncated": " · seuls les {count} premiers sont conservés, affinez pour réduire",
  "scanner.newValue": "Nouvelle valeur",
  "scanner.applyAllAria": "Valeur à appliquer à tous",
  "scanner.applyAll": "Appliquer à tous",
  "scanner.more": "Affinez pour voir les {count} autres.",
  "scanner.needValue": "Entrez d'abord une valeur numérique.",
  "scanner.scanFailed": "Scan impossible",

  "card.openFolder": "Ouvrir le dossier",
  "card.openFolderTitle": "Ouvrir dans l'explorateur : {path}",
  "card.openFolderFailed": "Impossible d'ouvrir le dossier de sauvegarde",
  "card.openFolderMissing": "Sauvegarde supprimée : le dossier n'existe plus sur le disque",
  "editor.tabRaw": "Code / Texte brut",
  "editor.tabHex": "Inspecteur hexadécimal",
  "editor.filterAll": "Tous",
  "editor.filterNumbers": "Nombres",
  "editor.filterStrings": "Textes",
  "editor.filterBooleans": "Booléens",
  "editor.filterModified": "Modifiés",
  "editor.addField": "Ajouter un champ",
  "editor.addFieldTitle": "Ajouter une nouvelle propriété",
  "editor.fieldName": "Nom de la clé",
  "editor.fieldSection": "Dossier / Section parent (optionnel)",
  "editor.fieldType": "Type",
  "editor.fieldValue": "Valeur",
  "editor.fieldAddConfirm": "Ajouter",
  "editor.fieldAdded": "Champ « {name} » ajouté",
  "editor.formatJson": "Formater le JSON",
  "editor.formatJsonDone": "JSON formaté avec succès",
  "editor.jsonValid": "JSON valide",
  "editor.jsonInvalid": "JSON invalide : {error}",
  "editor.rawHelp": "Modifiez directement le texte de la sauvegarde. Vos modifications seront ré-encodées fidèlement.",
  "editor.quickBoost": "Actions rapides",
  "editor.hexOffset": "Adresse",
  "editor.hexBytes": "Hexadécimal",
  "editor.hexAscii": "Texte ASCII",
  "editor.hexPrev": "Précédent",
  "editor.hexNext": "Suivant",
  "editor.hexGoto": "Aller à l'adresse (ex: 0x100)",
};

type Key = keyof typeof fr;
type Dict = Record<Key, string>;

const en: Dict = {
  "common.backup": "Backup",
  "common.cancel": "Cancel",
  "common.confirm": "Confirm",
  "common.close": "Close",
  "common.loading": "Loading…",
  "common.unexpectedError": "An unexpected error occurred.",
  "common.never": "never",
  "common.justNow": "just now",

  "units.b": "B",
  "units.kb": "KB",
  "units.mb": "MB",
  "units.gb": "GB",

  "nav.dashboard": "Dashboard",
  "nav.games": "My Games",
  "nav.editor": "Editor",
  "nav.settings": "Settings",
  "nav.aria": "Main navigation",

  "sidebar.scanning": "Scanning…",
  "sidebar.detected.one": "{count} game detected",
  "sidebar.detected.other": "{count} games detected",
  "sidebar.toLight": "Switch to light mode",
  "sidebar.toDark": "Switch to dark mode",
  "sidebar.language": "Language",

  "dash.title": "Welcome back",
  "dash.subtitle": "Back up before you play, edit afterwards.",
  "dash.subtitleScanning": "Looking for your games…",
  "dash.lastPlayed": "Last played · {when}",
  "dash.makeBackup": "Create a backup",
  "dash.openEditor": "Open in editor",
  "dash.emptyTitle": "No games yet",
  "dash.emptyBody": "Add a game's save folder from “My Games” to track it here.",
  "dash.goGames": "Go to My Games",
  "dash.statGames": "Tracked games",
  "dash.statSize": "Space used by saves",
  "dash.statEditable": "Editable files",
  "dash.recent": "Recently modified",
  "dash.seeAll": "See all",
  "dash.modifiedMeta": "{size} · modified {when}",

  "games.title": "My Games",
  "games.subtitle": "Save folders found on this PC.",
  "games.search": "Search for a game",
  "games.addFolder": "Add a folder",
  "games.rescan": "Rescan",
  "games.alreadyTracked": "This folder is already tracked.",
  "games.addFailed": "Couldn't add the folder",
  "games.none": "No games detected",
  "games.noResult": "No results",
  "games.noneBody": "Add a game's save folder to start tracking it.",
  "games.noResultBody": "Try another name.",

  "card.source.known": "Known game",
  "card.source.heuristic": "Auto-detected",
  "card.source.custom": "Custom folder",
  "card.meta.one": "{count} file · {size} · modified {when}",
  "card.meta.other": "{count} files · {size} · modified {when}",
  "card.backupBusy": "Backing up…",
  "card.import": "Import",
  "card.importTitle": "Import a save",
  "card.edit": "Edit",
  "card.editDisabled": "No editable .json or .ini file",
  "card.editOpen": "Open in editor",
  "card.history": "Backup history",

  "backups.title": "Backups · {name}",
  "backups.desc": "Restoring replaces the current save. Its state is archived first.",
  "backups.empty": "No backups for this game. Use “Backup” on its card to create one.",
  "backups.restore": "Restore",
  "backups.delete": "Delete this backup",
  "backups.readFailed": "Couldn't read backups",
  "backups.restored": "Save restored",
  "backups.restoredDesc": "{name} · the previous state was backed up",
  "backups.restoreFailed": "Couldn't restore",
  "backups.deleted": "Backup deleted",
  "backups.deleteFailed": "Couldn't delete",
  "card.delete": "Delete save",
  "card.missing": "Save deleted",
  "card.missingBody": "No files on this PC. Restore a backup from the history, or import a save.",
  "card.backupMissing": "Nothing to back up: the save no longer exists",
  "delete.title": "Delete save · {name}",
  "delete.desc": "This game's entire save folder will be removed from your PC.",
  "delete.summary.one": "{count} file ({size}) will be deleted:",
  "delete.summary.other": "{count} files ({size}) will be deleted:",
  "delete.closeGame": "Close the game first, otherwise deletion may fail.",
  "delete.backupFirst": "Create a backup before deleting",
  "delete.backupFirstHint": "Recommended: you'll be able to restore everything from the game's history.",
  "delete.noBackupWarn": "Without a backup, this deletion is permanent. There is no way back.",
  "delete.action": "Delete",
  "delete.actionForever": "Delete permanently",
  "delete.running": "Deleting…",
  "delete.done": "Save deleted",
  "delete.doneBackup": "{name} · backup created, restorable from the history",
  "delete.doneForever": "{name} · permanently deleted",
  "delete.failed": "Couldn't delete",
  "label.beforeDelete": "before delete",
  "backups.deleteAll": "Delete all",
  "backups.deleteAllAsk.one": "Delete this game's only backup?",
  "backups.deleteAllAsk.other": "Delete all {count} backups of this game?",
  "backups.deleteAllDone": "All backups deleted",
  "label.manual": "manual",
  "label.beforeEdit": "before edit",
  "label.beforeReplace": "before replace",

  "import.title": "Import a save · {name}",
  "import.desc": "Choose what you downloaded. Close the game before importing.",
  "import.zip": ".zip archive",
  "import.folder": "Folder",
  "import.file": "Single file",
  "import.pickFailed": "Couldn't select",
  "import.done": "Save imported",
  "import.doneDesc": "{name} · the previous version is in your backups",
  "import.failed": "Import failed",
  "import.note": "A backup of the current save is created automatically before it is replaced.",
  "import.running": "Importing…",

  "toast.scanFailed": "Scan failed",
  "toast.backupCreated": "Backup created",
  "toast.backupFailed": "Backup failed",

  "settings.title": "Settings",
  "settings.subtitle": "Your settings are stored on this computer.",
  "settings.appearance": "Appearance",
  "settings.appearanceDesc": "Choose the language, mode and accent color.",
  "settings.language": "Language",
  "settings.mode": "Mode",
  "settings.mode.system": "System",
  "settings.mode.dark": "Dark",
  "settings.mode.light": "Light",
  "settings.accent": "Accent color",
  "settings.accent.violet": "Violet",
  "settings.accent.blue": "Blue",
  "settings.accent.emerald": "Emerald",
  "settings.accent.rose": "Rose",
  "settings.accent.amber": "Amber",
  "settings.accent.fuchsia": "Fuchsia",
  "settings.backupBefore": "Back up before every edit",
  "settings.backupBeforeDesc": "Creates an archive of the save before writing to a file from the editor.",
  "settings.backupBeforeAria": "Back up before editing",
  "settings.keep": "Backups kept per game",
  "settings.keepDesc": "The oldest ones are deleted automatically.",
  "settings.unlimited": "Unlimited",
  "settings.customFolders": "Manually added folders",
  "settings.customNone": "None. Add some from “My Games”.",
  "settings.unfollow": "Stop tracking this folder",
  "settings.location": "Backups location",

  "editor.title": "Editor",
  "editor.pickSubtitle": "Choose a game, or open a save file directly.",
  "editor.openFile": "Open a file…",
  "editor.formats":
    "Formats recognized automatically: JSON and INI, even compressed (gzip, zlib) or encoded (base64, RPG Maker). Other files open in the value scanner.",
  "editor.filesEditable.one": "{count} editable file",
  "editor.filesEditable.other": "{count} editable files",
  "editor.rootValue": "(root value)",
  "editor.general": "General",
  "editor.changeGame": "Change game",
  "editor.closeFile": "Close file",
  "editor.searchPh": "Search a name or value",
  "editor.searchAria": "Search a field or value",
  "editor.noEditable": "No editable files.",
  "editor.selectLeft": "Select a file on the left.",
  "editor.tabScanner": "Value scanner",
  "editor.tabFields": "Fields",
  "editor.tabChanges": "Changes",
  "editor.layersTitle": "Detected layers, then format",
  "editor.reload": "Reload from disk",
  "editor.warnClose": "Close the game before saving.",
  "editor.warnIni": "INI file comments are not preserved.",
  "editor.warnTruncated": "Large file: only the first 3000 fields are shown.",
  "editor.keyValues": "Key values",
  "editor.noMatch": "No field matches your search.",
  "editor.noChanges": "No changes",
  "editor.pending.one": "{count} pending change",
  "editor.pending.other": "{count} pending changes",
  "editor.undo": "Cancel",
  "editor.saveAs": "Save as…",
  "editor.saveAsTitle": "Save a copy without touching the original",
  "editor.save": "Save",
  "editor.saving": "Saving…",
  "editor.unreadable": "Unreadable file",
  "editor.readFailed": "Couldn't read",
  "editor.openFailed": "Couldn't open",
  "editor.copySaved": "Copy saved",
  "editor.saved": "Save modified",
  "editor.savedDesc.one": "{count} value written to {file}",
  "editor.savedDesc.other": "{count} values written to {file}",
  "editor.saveFailed": "Couldn't save",
  "editor.compareFailed": "Couldn't compare",
  "editor.snapshotTaken": "Snapshot taken",
  "editor.snapshotDesc": "Play, save in-game, then click Reload.",

  "field.modified": "modified",
  "field.reset": "Restore the original value",

  "changes.pending": "Pending save",
  "changes.revertAll": "Cancel all",
  "changes.none": "No changes in progress.",
  "changes.revertOne": "Cancel this change",
  "changes.snapTitle": "Before / after a play session",
  "changes.snapDesc":
    "Take a snapshot, play, save in-game, then reload: only the values that changed will appear here.",
  "changes.snapshot": "Snapshot",
  "changes.snapshotNew": "New snapshot",
  "changes.reload": "Reload",
  "changes.snapEmpty": "No difference since the snapshot (reload after playing).",
  "changes.compare": "Compare with a backup",
  "changes.pickBackup": "Choose a backup…",
  "changes.pickBackupAria": "Choose a backup",
  "changes.comparing": "Comparing…",
  "changes.compareEmpty": "No difference with this backup.",

  "scanner.kind.i32": "32-bit integer",
  "scanner.kind.i64": "64-bit integer",
  "scanner.kind.f32": "32-bit float",
  "scanner.kind.f64": "64-bit float",
  "scanner.help1":
    "This file is binary: it has no field names. Search for the value you see in-game (e.g. your gold), change it in-game, save, click “Reload”, then ",
  "scanner.refine": "Refine",
  "scanner.help2": " with the new value. Only the right location remains.",
  "scanner.valuePh": "Value to search",
  "scanner.newScan": "New scan",
  "scanner.noResult": "No results.",
  "scanner.results.one": "{count} result",
  "scanner.results.other": "{count} results",
  "scanner.truncated": " · only the first {count} are kept, refine to narrow down",
  "scanner.newValue": "New value",
  "scanner.applyAllAria": "Value to apply to all",
  "scanner.applyAll": "Apply to all",
  "scanner.more": "Refine to see the other {count}.",
  "scanner.needValue": "Enter a numeric value first.",
  "scanner.scanFailed": "Scan failed",

  "card.openFolder": "Open folder",
  "card.openFolderTitle": "Open in file explorer: {path}",
  "card.openFolderFailed": "Unable to open save folder",
  "card.openFolderMissing": "Save deleted: folder no longer exists on disk",
  "editor.tabRaw": "Raw text / Code",
  "editor.tabHex": "Hex inspector",
  "editor.filterAll": "All",
  "editor.filterNumbers": "Numbers",
  "editor.filterStrings": "Strings",
  "editor.filterBooleans": "Booleans",
  "editor.filterModified": "Modified",
  "editor.addField": "Add field",
  "editor.addFieldTitle": "Add a new property",
  "editor.fieldName": "Key name",
  "editor.fieldSection": "Parent folder / section (optional)",
  "editor.fieldType": "Type",
  "editor.fieldValue": "Value",
  "editor.fieldAddConfirm": "Add",
  "editor.fieldAdded": "Field \"{name}\" added",
  "editor.formatJson": "Format JSON",
  "editor.formatJsonDone": "JSON formatted successfully",
  "editor.jsonValid": "Valid JSON",
  "editor.jsonInvalid": "Invalid JSON: {error}",
  "editor.rawHelp": "Directly edit the raw save text. Your changes will be faithfully re-encoded.",
  "editor.quickBoost": "Quick actions",
  "editor.hexOffset": "Offset",
  "editor.hexBytes": "Hexadecimal",
  "editor.hexAscii": "ASCII text",
  "editor.hexPrev": "Previous",
  "editor.hexNext": "Next",
  "editor.hexGoto": "Go to offset (e.g. 0x100)",
};

const es: Dict = {
  "common.backup": "Backup",
  "common.cancel": "Cancelar",
  "common.confirm": "Confirmar",
  "common.close": "Cerrar",
  "common.loading": "Cargando…",
  "common.unexpectedError": "Ha ocurrido un error inesperado.",
  "common.never": "nunca",
  "common.justNow": "ahora mismo",

  "units.b": "B",
  "units.kb": "KB",
  "units.mb": "MB",
  "units.gb": "GB",

  "nav.dashboard": "Panel",
  "nav.games": "Mis juegos",
  "nav.editor": "Editor",
  "nav.settings": "Ajustes",
  "nav.aria": "Navegación principal",

  "sidebar.scanning": "Analizando…",
  "sidebar.detected.one": "{count} juego detectado",
  "sidebar.detected.other": "{count} juegos detectados",
  "sidebar.toLight": "Cambiar a modo claro",
  "sidebar.toDark": "Cambiar a modo oscuro",
  "sidebar.language": "Idioma",

  "dash.title": "Bienvenido de nuevo",
  "dash.subtitle": "Haz un backup antes de jugar, edita después.",
  "dash.subtitleScanning": "Buscando tus juegos…",
  "dash.lastPlayed": "Última partida · {when}",
  "dash.makeBackup": "Hacer un backup",
  "dash.openEditor": "Abrir en el editor",
  "dash.emptyTitle": "Aún no hay juegos",
  "dash.emptyBody": "Añade la carpeta de guardado de un juego desde «Mis juegos» para seguirlo aquí.",
  "dash.goGames": "Ir a Mis juegos",
  "dash.statGames": "Juegos en seguimiento",
  "dash.statSize": "Espacio ocupado por los guardados",
  "dash.statEditable": "Archivos editables",
  "dash.recent": "Modificados recientemente",
  "dash.seeAll": "Ver todo",
  "dash.modifiedMeta": "{size} · modificado {when}",

  "games.title": "Mis juegos",
  "games.subtitle": "Las carpetas de guardado encontradas en este PC.",
  "games.search": "Buscar un juego",
  "games.addFolder": "Añadir una carpeta",
  "games.rescan": "Volver a analizar",
  "games.alreadyTracked": "Esta carpeta ya está en seguimiento.",
  "games.addFailed": "No se pudo añadir la carpeta",
  "games.none": "Ningún juego detectado",
  "games.noResult": "Sin resultados",
  "games.noneBody": "Añade la carpeta de guardado de un juego para empezar a seguirlo.",
  "games.noResultBody": "Prueba con otro nombre.",

  "card.source.known": "Juego reconocido",
  "card.source.heuristic": "Detectado automáticamente",
  "card.source.custom": "Carpeta personalizada",
  "card.meta.one": "{count} archivo · {size} · modificado {when}",
  "card.meta.other": "{count} archivos · {size} · modificado {when}",
  "card.backupBusy": "Backup…",
  "card.import": "Importar",
  "card.importTitle": "Importar un guardado",
  "card.edit": "Editar",
  "card.editDisabled": "Ningún archivo .json o .ini editable",
  "card.editOpen": "Abrir en el editor",
  "card.history": "Historial de backups",

  "backups.title": "Backups · {name}",
  "backups.desc": "Restaurar reemplaza el guardado actual. Su estado se archiva antes.",
  "backups.empty": "No hay backups de este juego. Usa «Backup» en su tarjeta para crear uno.",
  "backups.restore": "Restaurar",
  "backups.delete": "Eliminar este backup",
  "backups.readFailed": "No se pudieron leer los backups",
  "backups.restored": "Guardado restaurado",
  "backups.restoredDesc": "{name} · el estado anterior se ha guardado",
  "backups.restoreFailed": "No se pudo restaurar",
  "backups.deleted": "Backup eliminado",
  "backups.deleteFailed": "No se pudo eliminar",
  "card.delete": "Eliminar partida guardada",
  "card.missing": "Partida eliminada",
  "card.missingBody": "No hay archivos en este PC. Restaura un backup desde el historial o importa una partida.",
  "card.backupMissing": "Nada que respaldar: la partida ya no existe",
  "delete.title": "Eliminar partida guardada · {name}",
  "delete.desc": "Se eliminará del PC toda la carpeta de guardado de este juego.",
  "delete.summary.one": "Se eliminará {count} archivo ({size}):",
  "delete.summary.other": "Se eliminarán {count} archivos ({size}):",
  "delete.closeGame": "Cierra el juego antes de continuar; si no, la eliminación puede fallar.",
  "delete.backupFirst": "Crear un backup antes de eliminar",
  "delete.backupFirstHint": "Recomendado: podrás restaurarlo todo desde el historial del juego.",
  "delete.noBackupWarn": "Sin backup, esta eliminación es definitiva: no hay vuelta atrás.",
  "delete.action": "Eliminar",
  "delete.actionForever": "Eliminar definitivamente",
  "delete.running": "Eliminando…",
  "delete.done": "Partida eliminada",
  "delete.doneBackup": "{name} · backup creado, restaurable desde el historial",
  "delete.doneForever": "{name} · eliminada definitivamente",
  "delete.failed": "No se pudo eliminar",
  "label.beforeDelete": "antes de eliminar",
  "backups.deleteAll": "Eliminar todo",
  "backups.deleteAllAsk.one": "¿Eliminar el único backup de este juego?",
  "backups.deleteAllAsk.other": "¿Eliminar los {count} backups de este juego?",
  "backups.deleteAllDone": "Todos los backups eliminados",
  "label.manual": "manual",
  "label.beforeEdit": "antes de editar",
  "label.beforeReplace": "antes de reemplazar",

  "import.title": "Importar un guardado · {name}",
  "import.desc": "Elige lo que has descargado. Cierra el juego antes de importar.",
  "import.zip": "Archivo .zip",
  "import.folder": "Carpeta",
  "import.file": "Archivo suelto",
  "import.pickFailed": "No se pudo seleccionar",
  "import.done": "Guardado importado",
  "import.doneDesc": "{name} · la versión anterior está en tus backups",
  "import.failed": "No se pudo importar",
  "import.note": "Se crea automáticamente un backup del guardado actual antes de reemplazarlo.",
  "import.running": "Importando…",

  "toast.scanFailed": "No se pudo analizar",
  "toast.backupCreated": "Backup creado",
  "toast.backupFailed": "No se pudo crear el backup",

  "settings.title": "Ajustes",
  "settings.subtitle": "Tus ajustes se guardan en este ordenador.",
  "settings.appearance": "Apariencia",
  "settings.appearanceDesc": "Elige el idioma, el modo y el color de acento.",
  "settings.language": "Idioma",
  "settings.mode": "Modo",
  "settings.mode.system": "Sistema",
  "settings.mode.dark": "Oscuro",
  "settings.mode.light": "Claro",
  "settings.accent": "Color de acento",
  "settings.accent.violet": "Violeta",
  "settings.accent.blue": "Azul",
  "settings.accent.emerald": "Esmeralda",
  "settings.accent.rose": "Rosa",
  "settings.accent.amber": "Ámbar",
  "settings.accent.fuchsia": "Fucsia",
  "settings.backupBefore": "Backup antes de cada modificación",
  "settings.backupBeforeDesc": "Crea un archivo del guardado antes de escribir en un archivo desde el editor.",
  "settings.backupBeforeAria": "Backup antes de modificar",
  "settings.keep": "Backups conservados por juego",
  "settings.keepDesc": "Los más antiguos se eliminan automáticamente.",
  "settings.unlimited": "Ilimitado",
  "settings.customFolders": "Carpetas añadidas manualmente",
  "settings.customNone": "Ninguna. Añade alguna desde «Mis juegos».",
  "settings.unfollow": "Dejar de seguir esta carpeta",
  "settings.location": "Ubicación de los backups",

  "editor.title": "Editor",
  "editor.pickSubtitle": "Elige un juego o abre directamente un archivo de guardado.",
  "editor.openFile": "Abrir un archivo…",
  "editor.formats":
    "Formatos reconocidos automáticamente: JSON e INI, incluso comprimidos (gzip, zlib) o codificados (base64, RPG Maker). Los demás archivos se abren en el escáner de valores.",
  "editor.filesEditable.one": "{count} archivo editable",
  "editor.filesEditable.other": "{count} archivos editables",
  "editor.rootValue": "(valor raíz)",
  "editor.general": "General",
  "editor.changeGame": "Cambiar de juego",
  "editor.closeFile": "Cerrar el archivo",
  "editor.searchPh": "Buscar un nombre o un valor",
  "editor.searchAria": "Buscar un campo o un valor",
  "editor.noEditable": "Ningún archivo editable.",
  "editor.selectLeft": "Selecciona un archivo a la izquierda.",
  "editor.tabScanner": "Escáner de valores",
  "editor.tabFields": "Campos",
  "editor.tabChanges": "Cambios",
  "editor.layersTitle": "Capas detectadas y luego formato",
  "editor.reload": "Recargar desde el disco",
  "editor.warnClose": "Cierra el juego antes de guardar.",
  "editor.warnIni": "Los comentarios de un archivo INI no se conservan.",
  "editor.warnTruncated": "Archivo voluminoso: solo se muestran los 3000 primeros campos.",
  "editor.keyValues": "Valores clave",
  "editor.noMatch": "Ningún campo coincide con la búsqueda.",
  "editor.noChanges": "Sin modificaciones",
  "editor.pending.one": "{count} modificación pendiente",
  "editor.pending.other": "{count} modificaciones pendientes",
  "editor.undo": "Cancelar",
  "editor.saveAs": "Guardar como…",
  "editor.saveAsTitle": "Guardar una copia sin tocar el original",
  "editor.save": "Guardar",
  "editor.saving": "Guardando…",
  "editor.unreadable": "Archivo ilegible",
  "editor.readFailed": "No se pudo leer",
  "editor.openFailed": "No se pudo abrir",
  "editor.copySaved": "Copia guardada",
  "editor.saved": "Guardado modificado",
  "editor.savedDesc.one": "{count} valor escrito en {file}",
  "editor.savedDesc.other": "{count} valores escritos en {file}",
  "editor.saveFailed": "No se pudo guardar",
  "editor.compareFailed": "No se pudo comparar",
  "editor.snapshotTaken": "Instantánea tomada",
  "editor.snapshotDesc": "Juega, guarda en el juego y pulsa Recargar.",

  "field.modified": "modificado",
  "field.reset": "Restablecer el valor original",

  "changes.pending": "Pendientes de guardar",
  "changes.revertAll": "Cancelar todo",
  "changes.none": "Ninguna modificación en curso.",
  "changes.revertOne": "Cancelar esta modificación",
  "changes.snapTitle": "Antes / después de una partida",
  "changes.snapDesc":
    "Toma una instantánea, juega, guarda en el juego y recarga: aquí solo aparecerán los valores que han cambiado.",
  "changes.snapshot": "Instantánea",
  "changes.snapshotNew": "Nueva instantánea",
  "changes.reload": "Recargar",
  "changes.snapEmpty": "Sin diferencias desde la instantánea (recarga tras jugar).",
  "changes.compare": "Comparar con un backup",
  "changes.pickBackup": "Elegir un backup…",
  "changes.pickBackupAria": "Elegir un backup",
  "changes.comparing": "Comparando…",
  "changes.compareEmpty": "Sin diferencias con este backup.",

  "scanner.kind.i32": "Entero de 32 bits",
  "scanner.kind.i64": "Entero de 64 bits",
  "scanner.kind.f32": "Decimal de 32 bits",
  "scanner.kind.f64": "Decimal de 64 bits",
  "scanner.help1":
    "Este archivo es binario: no tiene nombres de campos. Busca el valor que ves en el juego (p. ej. tu oro), cámbialo en el juego, guarda, pulsa «Recargar» y luego ",
  "scanner.refine": "Refinar",
  "scanner.help2": " con el nuevo valor. Así solo queda la ubicación correcta.",
  "scanner.valuePh": "Valor a buscar",
  "scanner.newScan": "Nuevo escaneo",
  "scanner.noResult": "Sin resultados.",
  "scanner.results.one": "{count} resultado",
  "scanner.results.other": "{count} resultados",
  "scanner.truncated": " · solo se conservan los {count} primeros, refina para reducir",
  "scanner.newValue": "Nuevo valor",
  "scanner.applyAllAria": "Valor a aplicar a todos",
  "scanner.applyAll": "Aplicar a todos",
  "scanner.more": "Refina para ver los {count} restantes.",
  "scanner.needValue": "Introduce primero un valor numérico.",
  "scanner.scanFailed": "No se pudo escanear",

  "card.openFolder": "Abrir carpeta",
  "card.openFolderTitle": "Abrir en el explorador: {path}",
  "card.openFolderFailed": "No se pudo abrir la carpeta de guardado",
  "card.openFolderMissing": "Partida eliminada: la carpeta ya no existe en el disco",
  "editor.tabRaw": "Código / Texto sin formato",
  "editor.tabHex": "Inspector hexadecimal",
  "editor.filterAll": "Todos",
  "editor.filterNumbers": "Números",
  "editor.filterStrings": "Textos",
  "editor.filterBooleans": "Booleanos",
  "editor.filterModified": "Modificados",
  "editor.addField": "Añadir campo",
  "editor.addFieldTitle": "Añadir una nueva propiedad",
  "editor.fieldName": "Nombre de la clave",
  "editor.fieldSection": "Carpeta / Sección padre (opcional)",
  "editor.fieldType": "Tipo",
  "editor.fieldValue": "Valor",
  "editor.fieldAddConfirm": "Añadir",
  "editor.fieldAdded": "Campo « {name} » añadido",
  "editor.formatJson": "Formatear JSON",
  "editor.formatJsonDone": "JSON formateado con éxito",
  "editor.jsonValid": "JSON válido",
  "editor.jsonInvalid": "JSON inválido: {error}",
  "editor.rawHelp": "Edita directamente el texto de guardado. Tus cambios se volverán a codificar fielmente.",
  "editor.quickBoost": "Acciones rápidas",
  "editor.hexOffset": "Dirección",
  "editor.hexBytes": "Hexadecimal",
  "editor.hexAscii": "Texto ASCII",
  "editor.hexPrev": "Anterior",
  "editor.hexNext": "Siguiente",
  "editor.hexGoto": "Ir a la dirección (ej: 0x100)",
};

const DICTS: Record<Lang, Dict> = { fr, en, es };

/** Clés utilisables avec t() : les variantes de pluriel (.one/.other) sont regroupées sous leur base. */
type Base<K extends string> = K extends `${infer B}.one` ? B : K extends `${infer B}.other` ? B : K;
export type TKey = Base<Key>;
export type Params = Record<string, string | number>;

/* -------------------------------------------------------------------------- */
/*  Langue courante (module) : permet aux helpers hors composants (toasts,     */
/*  formatage) de traduire sans passer par un hook.                            */
/* -------------------------------------------------------------------------- */

const KEY = "savevault.lang";

function detectLang(): Lang {
  try {
    const saved = localStorage.getItem(KEY);
    if (saved === "fr" || saved === "en" || saved === "es") return saved;
  } catch {
    /* stockage indisponible */
  }
  const nav = (typeof navigator !== "undefined" ? navigator.language : "en").slice(0, 2).toLowerCase();
  return nav === "fr" || nav === "es" ? nav : "en";
}

let current: Lang = detectLang();
if (typeof document !== "undefined") document.documentElement.lang = current;

function translate(lang: Lang, key: TKey, params?: Params): string {
  const dict = DICTS[lang];
  let raw: string | undefined;
  if (params && typeof params.count === "number") {
    const rule = new Intl.PluralRules(LOCALES[lang]).select(params.count);
    raw = dict[`${key}.${rule}` as Key] ?? dict[`${key}.other` as Key];
  }
  raw ??= dict[key as Key] ?? fr[key as Key] ?? key;
  return raw.replace(/\{(\w+)\}/g, (_, name: string) => String(params?.[name] ?? `{${name}}`));
}

/** Traduction hors composant (toasts, messages d'erreur). Dans un composant, préférez useI18n().t pour re-rendre au changement de langue. */
export const tr = (key: TKey, params?: Params) => translate(current, key, params);

export const currentLang = () => current;

/* ------------------------------- Formatage -------------------------------- */

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} ${tr("units.b")}`;
  const units = [tr("units.kb"), tr("units.mb"), tr("units.gb")];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  const n = new Intl.NumberFormat(LOCALES[current], { maximumFractionDigits: v < 10 ? 1 : 0 }).format(v);
  return `${n} ${units[i]}`;
}

/** Date relative dans la langue courante, à partir d'un timestamp Unix (secondes). */
export function timeAgo(unixSecs: number | null | undefined): string {
  if (!unixSecs) return tr("common.never");
  const diff = unixSecs - Date.now() / 1000;
  const rtf = new Intl.RelativeTimeFormat(LOCALES[current], { numeric: "auto" });
  const steps: [Intl.RelativeTimeFormatUnit, number][] = [
    ["year", 31536000],
    ["month", 2592000],
    ["day", 86400],
    ["hour", 3600],
    ["minute", 60],
  ];
  for (const [unit, secs] of steps) {
    if (Math.abs(diff) >= secs) return rtf.format(Math.round(diff / secs), unit);
  }
  return tr("common.justNow");
}

export function formatDateTime(unixSecs: number): string {
  return new Date(unixSecs * 1000).toLocaleString(LOCALES[current], {
    day: "2-digit",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
}

/** Libellé d'un backup : les étiquettes connues sont traduites, les autres sont affichées telles quelles (tirets → espaces). */
export function backupLabel(label: string): string {
  switch (label) {
    case "manuel":
      return tr("label.manual");
    case "avant-edition":
      return tr("label.beforeEdit");
    case "avant-remplacement":
      return tr("label.beforeReplace");
    case "avant-suppression":
      return tr("label.beforeDelete");
    default:
      return label.replace(/-/g, " ");
  }
}

/* -------------------------------- Provider -------------------------------- */

interface Ctx {
  lang: Lang;
  setLang: (l: Lang) => void;
  t: (key: TKey, params?: Params) => string;
}

const I18nContext = createContext<Ctx | null>(null);

export function useI18n() {
  const ctx = useContext(I18nContext);
  if (!ctx) throw new Error("useI18n doit être utilisé dans <I18nProvider>");
  return ctx;
}

export function I18nProvider({ children }: { children: ReactNode }) {
  const [lang, setLangState] = useState<Lang>(current);

  const setLang = useCallback((l: Lang) => {
    current = l; // avant le re-rendu, pour que les helpers de formatage voient déjà la nouvelle langue
    document.documentElement.lang = l;
    try {
      localStorage.setItem(KEY, l);
    } catch {
      /* stockage indisponible : la langue reste valable pour la session */
    }
    setLangState(l);
  }, []);

  const value = useMemo<Ctx>(
    () => ({ lang, setLang, t: (key, params) => translate(lang, key, params) }),
    [lang, setLang],
  );
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}
