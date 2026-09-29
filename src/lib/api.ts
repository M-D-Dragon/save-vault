import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

export type GameSource = "known" | "heuristic" | "custom";

export interface DetectedGame {
  id: string;
  name: string;
  savePath: string;
  source: GameSource;
  fileCount: number;
  sizeBytes: number;
  lastModified: number | null;
  editableCount: number;
}

export interface BackupInfo {
  id: string;
  path: string;
  gameId: string;
  label: string;
  createdAt: number;
  sizeBytes: number;
}

export interface EditableFile {
  path: string;
  relative: string;
  format: "json" | "ini";
  sizeBytes: number;
  modified: number | null;
}

export type FieldKind = "number" | "string" | "boolean" | "null";
export interface Field {
  path: string[];
  kind: FieldKind;
  value: unknown;
}
export interface SaveDocument {
  format: "json" | "ini";
  fields: Field[];
  truncated: boolean;
}
export interface FieldChange {
  path: string[];
  value: unknown;
}

// --- Mode démo : permet de prévisualiser l'interface dans un simple navigateur (npm run dev) ---
const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
const now = Math.floor(Date.now() / 1000);
const demoGames: DetectedGame[] = [
  { id: "elden-ring", name: "Elden Ring", savePath: "C:/Users/demo/AppData/Roaming/EldenRing", source: "known", fileCount: 6, sizeBytes: 28_400_000, lastModified: now - 3600, editableCount: 1 },
  { id: "stardew-valley", name: "Stardew Valley", savePath: "C:/Users/demo/AppData/Roaming/StardewValley/Saves", source: "known", fileCount: 14, sizeBytes: 3_900_000, lastModified: now - 86400 * 2, editableCount: 2 },
  { id: "hollow-knight", name: "Hollow Knight", savePath: "C:/Users/demo/AppData/LocalLow/Team Cherry/Hollow Knight", source: "known", fileCount: 8, sizeBytes: 1_100_000, lastModified: now - 86400 * 9, editableCount: 0 },
  { id: "my-indie", name: "Lantern Drift", savePath: "C:/Users/demo/Saved Games/Lantern Drift", source: "heuristic", fileCount: 3, sizeBytes: 220_000, lastModified: now - 86400 * 30, editableCount: 1 },
];
const demoDoc: SaveDocument = {
  format: "json",
  truncated: false,
  fields: [
    { path: ["player", "name"], kind: "string", value: "Aria" },
    { path: ["player", "gold"], kind: "number", value: 12450 },
    { path: ["player", "level"], kind: "number", value: 27 },
    { path: ["player", "hardcore"], kind: "boolean", value: false },
    { path: ["stats", "kills"], kind: "number", value: 812 },
    { path: ["stats", "playTime"], kind: "number", value: 93211.5 },
    { path: ["settings", "difficulty"], kind: "string", value: "normal" },
  ],
};
const demo: Record<string, unknown> = {
  scan_games: demoGames,
  get_backups_dir: "C:/Users/demo/AppData/Roaming/com.savevault.app/backups",
  create_backup: { id: "20260929-120000_manuel.zip", path: "", gameId: "x", label: "manuel", createdAt: now, sizeBytes: 1_200_000 },
  list_backups: [],
  list_editable_files: [{ path: "demo/save.json", relative: "slot1/save.json", format: "json", sizeBytes: 4200, modified: now }],
  read_save_file: demoDoc,
};
const call = <T>(cmd: string, args?: Record<string, unknown>): Promise<T> =>
  inTauri ? invoke<T>(cmd, args) : Promise.resolve((demo[cmd] ?? null) as T);

// --- Commandes ---
export const scanGames = (extraPaths: string[]) => call<DetectedGame[]>("scan_games", { extraPaths });
export const getBackupsDir = () => call<string>("get_backups_dir");
export const createBackup = (game: DetectedGame, label: string, maxBackups: number) =>
  call<BackupInfo>("create_backup", { gameId: game.id, savePath: game.savePath, label, maxBackups });
export const listBackups = (gameId: string) => call<BackupInfo[]>("list_backups", { gameId });
export const deleteBackup = (gameId: string, backupId: string) =>
  call<void>("delete_backup", { gameId, backupId });
export const restoreBackup = (game: DetectedGame, backupId: string, maxBackups: number) =>
  call<void>("restore_backup", { gameId: game.id, backupId, savePath: game.savePath, maxBackups });
export const importSave = (game: DetectedGame, sourcePath: string, maxBackups: number) =>
  call<void>("import_save", { gameId: game.id, sourcePath, savePath: game.savePath, maxBackups });
export const listEditableFiles = (savePath: string) => call<EditableFile[]>("list_editable_files", { savePath });
export const readSaveFile = (path: string) => call<SaveDocument>("read_save_file", { path });
export const writeSaveFile = (path: string, changes: FieldChange[]) =>
  call<void>("write_save_file", { path, changes });

/** Ouvre le sélecteur de fichier/dossier natif. */
export async function pickPath(kind: "folder" | "zip" | "file"): Promise<string | null> {
  if (!inTauri) return kind === "folder" ? "C:/Users/demo/Downloads/save-folder" : "C:/Users/demo/Downloads/save.zip";
  const res = await open({
    multiple: false,
    directory: kind === "folder",
    filters: kind === "zip" ? [{ name: "Archive", extensions: ["zip"] }] : undefined,
  });
  return typeof res === "string" ? res : null;
}
