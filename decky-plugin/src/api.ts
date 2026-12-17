import { callable } from "@decky/api";

export type SyncDirection = "up_to_date" | "upload" | "download" | "no_save_found" | "conflict" | "unverified";
export type SyncMode = "auto" | "force_upload" | "force_download";
export type SaveSourceKind =
  | "emulator"
  | "eden"
  | "steam_auto"
  | "steam_heuristic"
  | "folder_auto"
  | "folder_heuristic"
  | "manual_override"
  | "custom_game"
  | "cloud_only";

export interface LocalSaveSummary {
  path: string;
  content_sha256: string;
  latest_mtime_ms: number;
  total_bytes: number;
  file_count: number;
}

export interface RemoteSaveManifest {
  format: number;
  game_id: string;
  game_name: string;
  content_sha256: string;
  latest_mtime_ms: number;
  uploaded_at_ms: number;
  total_bytes: number;
  compressed_bytes: number;
  file_count: number;
  device_name: string;
}

export interface BackupInfo {
  game_id: string;
  created_at_ms: number;
  original_latest_mtime_ms: number;
  total_bytes: number;
  compressed_bytes: number;
  file_count: number;
  content_sha256: string;
}

export interface GameRecord {
  game_id: string;
  name: string;
  steam_app_id?: number | null;
  shortcut_app_id?: number | null;
  proton_prefix?: string | null;
  alt_name?: string | null;
  cover_path?: string | null;
  source: SaveSourceKind;
  save_path?: string | null;
  manual_path?: string | null;
  candidate_paths: string[];
  local?: LocalSaveSummary | null;
  remote?: RemoteSaveManifest | null;
  backup?: BackupInfo | null;
  planned_direction: SyncDirection;
  is_favorite?: boolean;
  is_hidden?: boolean;
  has_custom_name?: boolean;
}

export interface SyncOutcome {
  game_id: string;
  name: string;
  direction: SyncDirection;
  next_direction: SyncDirection;
  replaced: boolean;
  backup_created: boolean;
  local?: LocalSaveSummary | null;
  remote?: RemoteSaveManifest | null;
  backup?: BackupInfo | null;
  message: string;
}

export interface SyncAllReport {
  outcomes: SyncOutcome[];
  uploaded: number;
  downloaded: number;
  up_to_date: number;
  skipped: number;
  errors: string[];
}

export interface CloudGameEntry {
  game_id: string;
  name: string;
  total_bytes: number;
  compressed_bytes: number;
  file_count: number;
  latest_mtime_ms: number;
  uploaded_at_ms: number;
  device_name: string;
}

export interface CloudStorageInfo {
  total_bytes?: number | null;
  used_bytes?: number | null;
  free_bytes?: number | null;
  trashed_bytes?: number | null;
  savesync_used_bytes: number;
  games: CloudGameEntry[];
}

export interface AuthState {
  connected: boolean;
  rclone_available: boolean;
  auth_in_progress: boolean;
  auth_url?: string | null;
  auth_error?: string | null;
  device_name: string;
  backups_dir: string;
  custom_backups_dir?: string | null;
  game_roots?: string[];
  favorites?: string[];
  hidden_games?: string[];
}

export interface UiSettings {
  sidebar_shortcut: boolean;
}

export interface CustomGameConfigEntry {
  game_id: string;
  name: string;
  save_path: string;
  steam_app_id?: number | null;
}

export interface SharedConfigBackup {
  format: number;
  updated_at_ms: number;
  updated_by: string;
  favorites: string[];
  hidden_games: string[];
  custom_names: Record<string, string>;
}

export interface DeviceConfigBackup {
  format: number;
  profile_id: string;
  device_name: string;
  os: string;
  updated_at_ms: number;
  manual_paths: Record<string, string>;
  custom_games: CustomGameConfigEntry[];
  game_roots: string[];
  backups_dir?: string | null;
  favorites: string[];
  hidden_games: string[];
  custom_names: Record<string, string>;
}

export interface CloudConfigOverview {
  current_os: string;
  current_device: string;
  current_profile_id: string;
  shared?: SharedConfigBackup | null;
  profiles: DeviceConfigBackup[];
}

export interface ConfigRestoreOutcome {
  ok: boolean;
  mode: string;
  profile_name: string;
  manual_paths_count: number;
  game_roots_count: number;
  custom_games_count: number;
  favorites_count: number;
  hidden_count: number;
  custom_names_count: number;
  message: string;
}

export const getUiSettings = callable<[], UiSettings>("get_ui_settings");
export const saveUiSettings = callable<[patch: Partial<UiSettings>], UiSettings>("save_ui_settings");
export const getStatus = callable<[], AuthState>("get_status");
export const startAuth = callable<[], { started: boolean }>("start_auth");
export const cancelAuth = callable<[], { cancelled: boolean }>("cancel_auth");
export const disconnectCloud = callable<[], { ok: boolean; message: string }>("disconnect");
export const scanGames = callable<[], GameRecord[]>("scan_games");
export const syncGame = callable<[game_id: string, mode?: string, save_path?: string | null, game_name?: string | null, expected?: SyncDirection], SyncOutcome | { error: string }>("sync_game");
export const syncAll = callable<[favorites_only?: boolean], SyncAllReport>("sync_all");
export const restoreBackup = callable<[game_id: string, save_path?: string | null, game_name?: string | null], SyncOutcome | { error: string }>("restore_backup");
export const deleteLocalBackup = callable<[game_id: string], { ok: boolean }>("delete_local_backup");
export const getCloudStorage = callable<[], CloudStorageInfo>("get_cloud_storage");
export const deleteCloudGame = callable<[game_id: string], { ok: boolean }>("delete_cloud_game");
export const setManualPath = callable<[game_id: string, save_path: string], { ok: boolean }>("set_manual_path");
export const clearManualPath = callable<[game_id: string], { ok: boolean }>("clear_manual_path");
export const addCustomGame = callable<[name: string, save_path?: string, cloud_id?: string], { ok: boolean; game_id: string }>("add_custom_game");
export const removeCustomGame = callable<[game_id: string], { ok: boolean }>("remove_custom_game");
export const addGameRoot = callable<[folder_path: string], { ok: boolean; game_roots: string[] }>("add_game_root");
export const removeGameRoot = callable<[folder_path: string], { ok: boolean; game_roots: string[] }>("remove_game_root");
export const loadLocalCovers = callable<[items: Array<{ game_id: string; cover_path: string }>], Record<string, string>>("load_local_covers");
export const fetchCovers = callable<[force?: boolean], Record<string, string>>("fetch_covers");
export const toggleFavorite = callable<[game_id: string], { ok: boolean; is_favorite: boolean }>("toggle_favorite");
export const setHidden = callable<[game_id: string, hidden: boolean], { ok: boolean; hidden: boolean }>("set_hidden");
export const renameGame = callable<[game_id: string, new_name: string], { ok: boolean; name: string }>("rename_game");
export const setBackupsDir = callable<[folder_path: string], { ok: boolean; backups_dir: string }>("set_backups_dir");
export const clearBackupsDir = callable<[], { ok: boolean; backups_dir: string }>("clear_backups_dir");
export const refreshCover = callable<[game_id: string], { ok: boolean; cover_data_url?: string | null }>("refresh_cover");
export const backupConfigCloud = callable<[], DeviceConfigBackup>("backup_config_cloud");
export const listCloudConfigs = callable<[], CloudConfigOverview>("list_cloud_configs");
export const restoreConfigCloud = callable<[profile_id?: string, shared_only?: boolean], ConfigRestoreOutcome>("restore_config_cloud");

export const syncFiles = callable<
  [gameId: string, path: string, save: boolean, files: string[] | null],
  { files?: string[]; selected?: string[] | null; error?: string }
>("sync_files");

export const coverOptions = callable<[query:string], string[]>("cover_options");
export const chooseCover = callable<[id:string,path:string], string>("choose_cover");

export const gridKey = callable<[key:string],boolean>("grid_key");
