import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";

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
  /** Vrai si la sauvegarde a été supprimée mais qu'il reste des backups (restaurables). */
  missing?: boolean;
  /** Identifiant d'application Steam pour la jaquette officielle. */
  steamAppId?: number;
  launcher: string;
  engine: string;
}

export interface GlobalGameEntry {
  id: string;
  name: string;
  originalPath: string;
  pathTemplate?: string;
  launcher: string;
  engine: string;
  steamAppId?: number;
  fileCount: number;
  sizeBytes: number;
  zipPrefix: string;
  resolvedTargetPath?: string;
  alreadyExists?: boolean;
}

export interface GlobalBackupManifest {
  version: number;
  createdAt: number;
  appVersion: string;
  totalGames: number;
  totalSizeBytes: number;
  games: GlobalGameEntry[];
}

export interface GlobalImportReport {
  importedGames: number;
  skippedGames: number;
  errors: string[];
}

export interface BackupInfo {
  id: string;
  path: string;
  gameId: string;
  gameName?: string;
  label: string;
  createdAt: number;
  sizeBytes: number;
  pinned?: boolean;
}

export interface EditableFile {
  path: string;
  relative: string;
  format: string;
  sizeBytes: number;
  modified: number | null;
}

export type FieldKind = "number" | "string" | "boolean" | "null";
export interface Field {
  path: string[];
  kind: FieldKind;
  value: unknown;
}
export interface AutoDecryptInfo {
  title: string;
  detail: string;
  confidence: number;
  spec: DecryptSpec;
}

export interface SaveDocument {
  format: "json" | "ini" | "binary" | "gvas" | "nrbf" | "sol" | "renpy" | "reg" | "xml" | "wgs" | "sqlite" | "dat1" | "msgpack" | "bethesda" | "bnd4" | "nbt" | "redengine" | "aot2" | "esf" | "reengine" | "northlight" | "gtasa_de" | (string & {});
  /**
   * Couches retirées automatiquement : gzip, zlib, base64, lzstring, unity_binary, palworld…
   * Une étiquette peut porter un détail après « : » (`palworld:31`, `base64:url,nopad`) : il doit
   * être renvoyé tel quel à `encodeSaveCode` ; utiliser `layerName()` pour comparer.
   */
  layers: string[];
  fields: Field[];
  truncated: boolean;
  /** Une partie du fichier n'a pas pu être lue : certains champs ne sont pas affichés. */
  partial: boolean;
  sizeBytes: number;
  rawText?: string;
  autoDecrypt?: AutoDecryptInfo;
  note?: string;
}
export interface FieldChange {
  path: string[];
  value: unknown;
}
export interface FieldDiff {
  path: string[];
  before: unknown | null;
  after: unknown | null;
}
export type NumKind = "i32" | "i64" | "f32" | "f64";
export interface ScanHit {
  offset: number;
  value: number;
}
export interface ScanResult {
  hits: ScanHit[];
  total: number;
  truncated: boolean;
}
export interface BinaryEdit {
  offset: number;
  kind: NumKind;
  value: number;
}
export interface HexChunk {
  offset: number;
  totalSize: number;
  bytes: number[];
}
export type InstallKind = "portable" | "nsis" | "msi";
export interface AppRuntimeInfo {
  version: string;
  installKind: InstallKind;
  portable: boolean;
}

export interface BinaryStringHit {
  offset: number;
  encoding: "ascii" | "utf16";
  text: string;
  nearbyOffset: number | null;
  nearbyI32: number | null;
}

export interface BinaryChunkTag {
  offset: number;
  tag: string;
  detail: string;
}

export interface BinaryCandidateNum {
  offset: number;
  kind: "i32" | "f32";
  value: number;
  context: string;
}

export interface BinaryAutoInspect {
  strings: BinaryStringHit[];
  chunks: BinaryChunkTag[];
  candidates: BinaryCandidateNum[];
}

export type CipherAlgorithm =
  | "headerOnly"
  | "xor"
  | "rollingXor"
  | "bitNot"
  | "rotateBits"
  | "byteSwap"
  | "byteShift"
  | "rc4"
  | "chaCha20"
  | "xteaCbc"
  | "blowfishEcb"
  | "blowfishCbc"
  | "desCbc"
  | "tripleDesCbc"
  | "unityEs3"
  | "aesEcb"
  | "aesCbc"
  | "aesCtr"
  | "aesCfb";

export interface SqliteColumn {
  name: string;
  colType: string;
  pk: boolean;
}

export interface SqliteTableInfo {
  name: string;
  rowCount: number;
  columns: SqliteColumn[];
}

export interface SqliteRow {
  rowid: number;
  values: unknown[];
}

export interface SqliteTablePage {
  table: string;
  columns: SqliteColumn[];
  rows: SqliteRow[];
  totalRows: number;
  page: number;
  pageSize: number;
}

export interface SqliteCellEdit {
  table: string;
  rowid: number;
  column: string;
  value: unknown;
}
export type KeyEncoding = "utf8" | "hex" | "sha256" | "md5";
export type PaddingMode = "pkcs7" | "zero" | "none";
export type IvMode = "prepended" | "zero" | "hex";

export interface DecryptSpec {
  algorithm: CipherAlgorithm;
  key: string;
  keyEncoding: KeyEncoding;
  padding: PaddingMode;
  ivMode: IvMode;
  ivHex: string;
  headerSkip: number;
  shift: number;
  unwrapOuterText: boolean;
}

export interface AutoCandidate {
  id: string;
  title: string;
  detail: string;
  detectedFormat: string;
  fieldCount: number;
  confidence: number;
  spec: DecryptSpec;
}

export interface EncryptionAnalysis {
  fileSize: number;
  entropy: number;
  aesBlockAligned: boolean;
  aesMinusIvAligned: boolean;
  printableRatio: number;
  outerEncoding: string | null;
  headHex: string;
  headAscii: string;
  embeddedSignatures: string[];
  candidates: AutoCandidate[];
}

export interface DecryptedPreview {
  document: SaveDocument;
  detectedFormat: string;
  hexPreview: string;
  textPreview: string | null;
  postLayers: string[];
}

export interface BinaryDiffEntry {
  offset: number;
  before: number;
  after: number;
}

export interface BinaryDiffResult {
  beforeSize: number;
  afterSize: number;
  totalDiffs: number;
  truncated: boolean;
  diffs: BinaryDiffEntry[];
}

export type MediaKind = "image" | "video";
export type MediaSource = "steam" | "nvidia" | "xbox" | "custom";

export interface MediaItem {
  id: string;
  path: string;
  thumbnailPath?: string;
  fileName: string;
  kind: MediaKind;
  ext: string;
  source: MediaSource;
  sizeBytes: number;
  modified: number;
  gameId?: string;
  gameName: string;
}

export interface GameMediaGroup {
  key: string;
  gameId?: string;
  gameName: string;
  steamAppId?: number;
  engine?: string;
  photoCount: number;
  videoCount: number;
  totalSizeBytes: number;
  latestModified: number;
  previewImage?: string;
  items: MediaItem[];
}

export interface MediaLibrary {
  totalPhotos: number;
  totalVideos: number;
  totalSizeBytes: number;
  duplicatesSkipped: number;
  groups: GameMediaGroup[];
}

export interface ChecksumReport {
  sizeBytes: number;
  crc32: string;
  adler32: string;
  md5: string;
  sha1: string;
  sha256: string;
  isFromsoftBnd4: boolean;
  fromsoftSlots: number;
}

export interface SaveMatchSuggestion {
  gameId?: string;
  gameName: string;
  targetSavePath: string;
  steamAppId?: number;
  engine: string;
  alreadyDetected: boolean;
  confidence: number;
  reason: string;
}

export interface ExternalSaveInspection {
  sourcePath: string;
  sourceKind: "zip" | "folder" | "file";
  fileCount: number;
  totalSizeBytes: number;
  detectedEngine?: string;
  sampleFiles: string[];
  suggestions: SaveMatchSuggestion[];
}

// --- Mode démo : permet de prévisualiser l'interface dans un simple navigateur (npm run dev) ---
const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
const now = Math.floor(Date.now() / 1000);
const demoGames: DetectedGame[] = [
  { id: "elden-ring", name: "Elden Ring", savePath: "C:/Users/demo/AppData/Roaming/EldenRing", source: "known", fileCount: 6, sizeBytes: 28_400_000, lastModified: now - 3600, editableCount: 1, steamAppId: 1245620, launcher: "steam", engine: "fromsoftware" },
  { id: "stardew-valley", name: "Stardew Valley", savePath: "C:/Users/demo/AppData/Roaming/StardewValley/Saves", source: "known", fileCount: 14, sizeBytes: 3_900_000, lastModified: now - 86400 * 2, editableCount: 2, steamAppId: 413150, launcher: "steam", engine: "custom" },
  { id: "hollow-knight", name: "Hollow Knight", savePath: "C:/Users/demo/AppData/LocalLow/Team Cherry/Hollow Knight", source: "known", fileCount: 8, sizeBytes: 1_100_000, lastModified: now - 86400 * 9, editableCount: 0, steamAppId: 367520, launcher: "steam", engine: "unity" },
  { id: "old-quest", name: "Old Quest", savePath: "C:/Users/demo/Documents/Old Quest/Saves", source: "heuristic", fileCount: 0, sizeBytes: 0, lastModified: null, editableCount: 0, missing: true, launcher: "other", engine: "custom" },
  { id: "my-indie", name: "Lantern Drift", savePath: "C:/Users/demo/Saved Games/Lantern Drift", source: "heuristic", fileCount: 3, sizeBytes: 220_000, lastModified: now - 86400 * 30, editableCount: 1, launcher: "epic", engine: "godot" },
];
/** Nom d'une couche sans son détail (`base64:url` → `base64`). */
export const layerName = (l: string) => l.split(":")[0];

const demoDoc: SaveDocument = {
  format: "json",
  layers: ["gzip", "base64"],
  sizeBytes: 2048,
  truncated: false,
  partial: false,
  rawText: JSON.stringify(
    {
      player: { name: "Aria", gold: 12450, level: 27, hardcore: false },
      stats: { kills: 812, playTime: 93211.5 },
      settings: { difficulty: "normal" },
    },
    null,
    2
  ),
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
const demoManifest: GlobalBackupManifest = {
  version: 1,
  createdAt: now - 3600,
  appVersion: "0.1.3",
  totalGames: demoGames.length,
  totalSizeBytes: demoGames.reduce((acc, g) => acc + g.sizeBytes, 0),
  games: demoGames.map((g) => ({
    id: g.id,
    name: g.name,
    originalPath: g.savePath,
    pathTemplate: `{SavedGames}/${g.name}`,
    launcher: g.launcher,
    engine: g.engine,
    steamAppId: g.steamAppId,
    fileCount: g.fileCount,
    sizeBytes: g.sizeBytes,
    zipPrefix: `games/${g.id}`,
    resolvedTargetPath: g.savePath,
    alreadyExists: !g.missing,
  })),
};
const demoBackups: BackupInfo[] = [
  { id: "20261001-203000_manuel.zip", path: "C:/Users/demo/AppData/Roaming/com.savevault.app/backups/elden-ring/20261001-203000_manuel.zip", gameId: "elden-ring", gameName: "Elden Ring", label: "manuel", createdAt: now - 3600, sizeBytes: 14_200_000 },
  { id: "20260930-184512_avant-edition.zip", path: "C:/Users/demo/AppData/Roaming/com.savevault.app/backups/elden-ring/20260930-184512_avant-edition.zip", gameId: "elden-ring", gameName: "Elden Ring", label: "avant-edition", createdAt: now - 86400, sizeBytes: 14_180_000 },
  { id: "20260928-142010_auto.zip", path: "C:/Users/demo/AppData/Roaming/com.savevault.app/backups/stardew-valley/20260928-142010_auto.zip", gameId: "stardew-valley", gameName: "Stardew Valley", label: "auto", createdAt: now - 86400 * 3, sizeBytes: 1_950_000 },
  { id: "20260920-091500_avant-suppression.zip", path: "C:/Users/demo/AppData/Roaming/com.savevault.app/backups/old-quest/20260920-091500_avant-suppression.zip", gameId: "old-quest", gameName: "Old Quest", label: "avant-suppression", createdAt: now - 86400 * 11, sizeBytes: 520_000 },
];
const demo: Record<string, unknown> = {
  scan_games: demoGames,
  get_backups_dir: "C:/Users/demo/AppData/Roaming/com.savevault.app/backups",
  create_backup: { id: "20260929-120000_manuel.zip", path: "", gameId: "x", label: "manuel", createdAt: now, sizeBytes: 1_200_000 },
  list_backups: [],
  list_all_backups: demoBackups,
  delete_save: null,
  delete_save_files: 1,
  delete_all_backups: 0,
  list_editable_files: [{ path: "demo/save.json", relative: "slot1/save.json", format: "json", sizeBytes: 4200, modified: now }],
  read_save_file: demoDoc,
  write_raw_save_file: null,
  write_export: null,
  compare_with_backup: [{ path: ["player", "gold"], before: 9000, after: 12450 }],
  scan_binary: { hits: [{ offset: 4096, value: 100 }, { offset: 8212, value: 100 }], total: 2, truncated: false },
  read_binary_chunk: { offset: 0, totalSize: 256, bytes: Array.from({ length: 256 }, (_, i) => (i * 7) % 256) },
  open_save_folder: null,
  allow_path: null,
  decode_save_code: demoDoc,
  edit_save_code: "eydwbGF5ZXInOiB7J25hbWUnOiAnQXJpYScsICdnb2xkJzogOTk5OTk5fX0=",
  encode_save_code: "eydwbGF5ZXInOiB7J25hbWUnOiAnQXJpYScsICdnb2xkJzogOTk5OTk5fX0=",
  export_all_games: demoManifest,
  inspect_global_backup: demoManifest,
  restore_global_backup: { importedGames: 2, skippedGames: 0, errors: [] },
  analyze_save_encryption: {
    fileSize: 4096,
    entropy: 7.94,
    aesBlockAligned: true,
    aesMinusIvAligned: true,
    printableRatio: 0.08,
    outerEncoding: null,
    headHex: "1D 28 3B 29 03 5A 5A 5A 58 00 5A 5A 04 5A 5A 5A",
    headAscii: ".(;).ZZZX.ZZ.ZZZ",
    embeddedSignatures: ["GVAS (Unreal Engine) @ +0x10"],
    candidates: [
      {
        id: "demo-xor",
        title: "XOR 1 octet (0x5A)",
        detail: "Clé XOR 0x5A trouvée par signature magique.",
        detectedFormat: "json",
        fieldCount: 7,
        confidence: 98,
        spec: {
          algorithm: "xor",
          key: "5A",
          keyEncoding: "hex",
          padding: "pkcs7",
          ivMode: "prepended",
          ivHex: "",
          headerSkip: 0,
          shift: 0,
          unwrapOuterText: true,
        },
      },
    ],
  },
  decrypt_save_preview: {
    document: demoDoc,
    detectedFormat: "json",
    hexPreview: "7B 22 70 6C 61 79 65 72 22 3A 20 7B 22 6E 61 6D",
    textPreview: demoDoc.rawText ?? null,
    postLayers: [],
  },
  write_decrypted_save_file: null,
  write_raw_decrypted_save_file: null,
  crack_xor_with_crib: [],
  auto_decrypt_all: [],
  auto_inspect_binary: { strings: [], chunks: [], candidates: [] },
  get_app_info: { version: "0.1.3", installKind: "portable", portable: true },
  install_app_update: null,
  toggle_pin_backup: true,
  open_media_external: null,
  diff_binary_with_backup: {
    beforeSize: 4096,
    afterSize: 4096,
    totalDiffs: 2,
    truncated: false,
    diffs: [
      { offset: 0x40, before: 0x10, after: 0xff },
      { offset: 0x41, before: 0x27, after: 0xff },
    ],
  },
  scan_media: {
    totalPhotos: 2,
    totalVideos: 1,
    totalSizeBytes: 18_420_000,
    groups: [
      {
        key: "steam:1245620",
        gameId: "elden-ring",
        gameName: "Elden Ring",
        steamAppId: 1245620,
        engine: "fromsoftware",
        photoCount: 1,
        videoCount: 1,
        totalSizeBytes: 16_200_000,
        latestModified: now - 1800,
        items: [
          {
            id: "demo-media-1",
            path: "C:/Program Files (x86)/Steam/userdata/12345/760/remote/1245620/screenshots/boss_victory.jpg",
            fileName: "boss_victory.jpg",
            kind: "image",
            ext: "jpg",
            source: "steam",
            sizeBytes: 2_100_000,
            modified: now - 3600,
            gameId: "elden-ring",
            gameName: "Elden Ring",
          },
          {
            id: "demo-media-2",
            path: "C:/Users/demo/Videos/Captures/Elden Ring/malenia_parry.mp4",
            fileName: "malenia_parry.mp4",
            kind: "video",
            ext: "mp4",
            source: "xbox",
            sizeBytes: 14_100_000,
            modified: now - 1800,
            gameId: "elden-ring",
            gameName: "Elden Ring",
          },
        ],
      },
      {
        key: "steam:413150",
        gameId: "stardew-valley",
        gameName: "Stardew Valley",
        steamAppId: 413150,
        engine: "custom",
        photoCount: 1,
        videoCount: 0,
        totalSizeBytes: 2_220_000,
        latestModified: now - 86400,
        items: [
          {
            id: "demo-media-3",
            path: "C:/Program Files (x86)/Steam/userdata/12345/760/remote/413150/screenshots/farm_year3.png",
            fileName: "farm_year3.png",
            kind: "image",
            ext: "png",
            source: "steam",
            sizeBytes: 2_220_000,
            modified: now - 86400,
            gameId: "stardew-valley",
            gameName: "Stardew Valley",
          },
        ],
      },
    ],
    duplicatesSkipped: 0,
  },
  file_checksums: {
    sizeBytes: 4096,
    crc32: "8A4F21C0",
    adler32: "1E2D09A1",
    md5: "d41d8cd98f00b204e9800998ecf8427e",
    sha1: "da39a3ee5e6b4b0d3255bfef95601890afd80709",
    sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    isFromsoftBnd4: false,
    fromsoftSlots: 0,
  },
  repair_fromsoft_checksums: 1,
  sqlite_list_tables: [
    {
      name: "players",
      rowCount: 2,
      columns: [
        { name: "id", colType: "INTEGER", pk: true },
        { name: "name", colType: "TEXT", pk: false },
        { name: "gold", colType: "INTEGER", pk: false },
      ],
    },
  ],
  sqlite_read_table: {
    table: "players",
    columns: [
      { name: "id", colType: "INTEGER", pk: true },
      { name: "name", colType: "TEXT", pk: false },
      { name: "gold", colType: "INTEGER", pk: false },
    ],
    rows: [
      { rowid: 1, values: [1, "Aria", 12450] },
      { rowid: 2, values: [2, "Lyra", 4200] },
    ],
    totalRows: 2,
    page: 0,
    pageSize: 50,
  },
  sqlite_apply_edits: 1,
  get_running_processes: [],
  is_portable_mode: false,
  inspect_external_save: {
    sourcePath: "C:/Users/demo/Downloads/EldenRing_NGPlus.zip",
    sourceKind: "zip",
    fileCount: 2,
    totalSizeBytes: 28_400_000,
    detectedEngine: "fromsoftware",
    sampleFiles: ["EldenRing/ER0000.sl2", "EldenRing/ER0000.sl2.bak"],
    suggestions: [
      {
        gameId: "elden-ring",
        gameName: "Elden Ring",
        targetSavePath: "C:/Users/demo/AppData/Roaming/EldenRing",
        steamAppId: 1245620,
        engine: "fromsoftware",
        alreadyDetected: true,
        confidence: 96,
        reason: "nom de dossier exact + même moteur",
      },
    ],
  },
  install_external_save: "elden-ring",
};
const call = <T>(cmd: string, args?: Record<string, unknown>): Promise<T> =>
  inTauri ? invoke<T>(cmd, args) : Promise.resolve((demo[cmd] ?? null) as T);

/** URL locale utilisable dans `<img>` et `<video>` via le protocole `asset://` de Tauri. */
export function mediaUrl(filePath: string): string {
  if (!inTauri) return filePath;
  return convertFileSrc(filePath);
}

// --- Commandes ---
export const scanGames = (extraPaths: string[]) => call<DetectedGame[]>("scan_games", { extraPaths });
export const getBackupsDir = () => call<string>("get_backups_dir");
export const createBackup = (game: DetectedGame, label: string, maxBackups: number, cloudMirrorDir?: string) =>
  call<BackupInfo>("create_backup", {
    gameId: game.id,
    savePath: game.savePath,
    label,
    maxBackups,
    cloudMirrorDir: cloudMirrorDir ?? null,
  });
export const fileChecksums = (path: string) => call<ChecksumReport>("file_checksums", { path });
export const repairFromsoftChecksums = (path: string) => call<number>("repair_fromsoft_checksums", { path });
export const sqliteListTables = (path: string) => call<SqliteTableInfo[]>("sqlite_list_tables", { path });
export const sqliteReadTable = (path: string, table: string, search?: string, page = 0, pageSize = 50) =>
  call<SqliteTablePage>("sqlite_read_table", { path, table, search: search ?? null, page, pageSize });
export const sqliteApplyEdits = (path: string, edits: SqliteCellEdit[], dest?: string) =>
  call<number>("sqlite_apply_edits", { path, edits, dest: dest ?? null });
export const getRunningProcesses = () => call<string[]>("get_running_processes");
export const isPortableMode = () => call<boolean>("is_portable_mode");
export const listBackups = (gameId: string) => call<BackupInfo[]>("list_backups", { gameId });
export const listAllBackups = () => call<BackupInfo[]>("list_all_backups");
export const deleteBackup = (gameId: string, backupId: string) =>
  call<void>("delete_backup", { gameId, backupId });
export const deleteAllBackups = (gameId: string) => call<number>("delete_all_backups", { gameId });
export const togglePinBackup = (gameId: string, backupId: string) =>
  call<boolean>("toggle_pin_backup", { gameId, backupId });
/** Supprime la sauvegarde complète du jeu. Avec `backupFirst`, un backup « avant suppression » est créé d'abord. */
export const deleteSave = (game: DetectedGame, backupFirst: boolean, maxBackups: number) =>
  call<void>("delete_save", {
    gameId: game.id,
    gameName: game.name,
    source: game.source,
    savePath: game.savePath,
    backupFirst,
    maxBackups,
  });
/** Supprime un ou plusieurs fichiers de sauvegarde spécifiques (ex. vieux slots). */
export const deleteSaveFiles = (
  game: DetectedGame,
  filePaths: string[],
  backupFirst: boolean,
  maxBackups: number,
) =>
  call<number>("delete_save_files", {
    gameId: game.id,
    savePath: game.savePath,
    filePaths,
    backupFirst,
    maxBackups,
  });
export const restoreBackup = (game: DetectedGame, backupId: string, maxBackups: number) =>
  call<void>("restore_backup", { gameId: game.id, backupId, savePath: game.savePath, maxBackups });
export const importSave = (game: DetectedGame, sourcePath: string, maxBackups: number) =>
  call<void>("import_save", { gameId: game.id, sourcePath, savePath: game.savePath, maxBackups });
/** Autorise l'édition d'un chemin choisi par l'utilisateur dans une boîte de dialogue native. */
const allowPath = (path: string) => call<void>("allow_path", { path });
export const listEditableFiles = (savePath: string) => call<EditableFile[]>("list_editable_files", { savePath });
export const readSaveFile = (path: string) => call<SaveDocument>("read_save_file", { path });
export const writeSaveFile = (path: string, changes: FieldChange[], dest?: string) =>
  call<void>("write_save_file", { path, changes, dest: dest ?? null });
export const writeRawSaveFile = (path: string, content: string, dest?: string) =>
  call<void>("write_raw_save_file", { path, content, dest: dest ?? null });
/** Écrit un texte tel quel dans un nouveau fichier (code collé déjà encodé). */
export const writeExport = (dest: string, content: string) => call<void>("write_export", { dest, content });
export const compareWithBackup = (game: DetectedGame, backupId: string, path: string) =>
  call<FieldDiff[]>("compare_with_backup", { gameId: game.id, backupId, savePath: game.savePath, path });
export const scanBinary = (path: string, kind: NumKind, value: number, restrict?: number[]) =>
  call<ScanResult>("scan_binary", { path, kind, value, restrict: restrict ?? null });
export const writeBinaryValues = (path: string, edits: BinaryEdit[], dest?: string) =>
  call<void>("write_binary_values", { path, edits, dest: dest ?? null });
export const readBinaryChunk = (path: string, offset: number, length: number) =>
  call<HexChunk>("read_binary_chunk", { path, offset, length });
export const scanBinaryStrings = (path: string) =>
  call<BinaryStringHit[]>("scan_binary_strings", { path });
export const autoInspectBinary = (path: string) =>
  call<BinaryAutoInspect>("auto_inspect_binary", { path });
export const getAppInfo = () => call<AppRuntimeInfo>("get_app_info");
export const installAppUpdate = (url: string, assetName: string, expectedSha256?: string | null) =>
  call<void>("install_app_update", { url, assetName, expectedSha256: expectedSha256 ?? null });
export const diffBinaryWithBackup = (game: DetectedGame, backupId: string, path: string) =>
  call<BinaryDiffResult>("diff_binary_with_backup", {
    gameId: game.id,
    backupId,
    savePath: game.savePath,
    path,
  });
export const openSaveFolder = (path: string) => call<void>("open_save_folder", { path });
export const scanMedia = (games: DetectedGame[], extraDirs: string[], includeAllMedia = false) =>
  call<MediaLibrary>("scan_media", { games, extraDirs, includeAllMedia });
export const inspectExternalSave = (sourcePath: string, games: DetectedGame[]) =>
  call<ExternalSaveInspection>("inspect_external_save", { sourcePath, games });
export const installExternalSave = (
  sourcePath: string,
  gameId: string | null,
  gameName: string,
  targetSavePath: string,
  maxBackups: number,
) =>
  call<string>("install_external_save", {
    sourcePath,
    gameId,
    gameName,
    targetSavePath,
    maxBackups,
  });
export const openMediaExternal = (path: string) => call<void>("open_media_external", { path });
export const decodeSaveCode = (code: string) => call<SaveDocument>("decode_save_code", { code });
/** Applique des champs modifiés à un code collé (tous formats) et renvoie le code ré-encodé à l'identique. */
export const editSaveCode = (code: string, changes: FieldChange[]) => call<string>("edit_save_code", { code, changes });
export const encodeSaveCode = (layers: string[], content: string) =>
  call<string>("encode_save_code", { layers, content });

export const exportAllGames = (games: DetectedGame[], destPath: string) =>
  call<GlobalBackupManifest>("export_all_games", { games, destPath });
export const inspectGlobalBackup = (archivePath: string) =>
  call<GlobalBackupManifest>("inspect_global_backup", { archivePath });
export const restoreGlobalBackup = (archivePath: string, selectedGameIds: string[], maxBackups: number) =>
  call<GlobalImportReport>("restore_global_backup", { archivePath, selectedGameIds, maxBackups });

export const analyzeSaveEncryption = (path: string) =>
  call<EncryptionAnalysis>("analyze_save_encryption", { path });
export const autoDecryptAll = (path: string, customKey?: string) =>
  call<AutoCandidate[]>("auto_decrypt_all", { path, customKey: customKey ?? null });
export const crackXorWithCrib = (path: string, crib: string, headerSkip: number) =>
  call<AutoCandidate[]>("crack_xor_with_crib", { path, crib, headerSkip });
export const decryptSavePreview = (path: string, spec: DecryptSpec) =>
  call<DecryptedPreview>("decrypt_save_preview", { path, spec });
export const writeDecryptedSaveFile = (path: string, spec: DecryptSpec, changes: FieldChange[], dest?: string) =>
  call<void>("write_decrypted_save_file", { path, spec, changes, dest: dest ?? null });
export const writeRawDecryptedSaveFile = (path: string, spec: DecryptSpec, content: string, dest?: string) =>
  call<void>("write_raw_decrypted_save_file", { path, spec, content, dest: dest ?? null });

/** Boîte « Enregistrer sous… » native. */
export async function pickSavePath(defaultName: string): Promise<string | null> {
  if (!inTauri) return "C:/Users/demo/Downloads/" + defaultName;
  const dest = (await save({ defaultPath: defaultName })) ?? null;
  if (dest) await allowPath(dest);
  return dest;
}

/** Ouvre le sélecteur de fichier/dossier natif. */
export async function pickPath(kind: "folder" | "zip" | "file"): Promise<string | null> {
  if (!inTauri) return kind === "folder" ? "C:/Users/demo/Downloads/save-folder" : "C:/Users/demo/Downloads/save.zip";
  const res = await open({
    multiple: false,
    directory: kind === "folder",
    filters: kind === "zip" ? [{ name: "Archive", extensions: ["zip"] }] : undefined,
  });
  const path = typeof res === "string" ? res : null;
  // Un fichier ouvert à la main peut se trouver n'importe où (autre disque, dossier du jeu…).
  if (path && kind === "file") await allowPath(path);
  return path;
}
