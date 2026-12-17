use serde::{Deserialize, Serialize};
use std::io;

pub const MAX_SAVE_BYTES: usize = 512 * 1024 * 1024;
pub const MAX_SAVE_FILES: usize = 20_000;
pub const MAX_LIST_BYTES: usize = 8 * 1024 * 1024;

pub fn validate_game_id(id: &str) -> io::Result<()> {
    if id.is_empty()
        || id.len() > 80
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid game ID format",
        ));
    }
    Ok(())
}

pub fn normalize_title_key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn sanitize_slug(prefix: &str, name: &str) -> String {
    let mut slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    while slug.contains("__") {
        slug = slug.replace("__", "_");
    }
    let slug = slug.trim_matches('_');
    let truncated: String = slug.chars().take(48).collect();
    let tail = if truncated.is_empty() {
        "game"
    } else {
        truncated.as_str()
    };
    format!("{prefix}_{tail}")
}

pub fn sanitize_custom_game_id(name: &str) -> String {
    sanitize_slug("custom", name)
}

pub fn sanitize_folder_game_id(name: &str) -> String {
    sanitize_slug("folder", name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncDirection {
    UpToDate,
    Upload,
    Download,
    NoSaveFound,
    Unverified,
    Conflict,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncMode {
    Auto,
    ForceUpload,
    ForceDownload,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveSourceKind {
    Emulator,
    Eden,
    SteamAuto,
    SteamHeuristic,
    FolderAuto,
    FolderHeuristic,
    ManualOverride,
    CustomGame,
    CloudOnly,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalSaveSummary {
    pub path: String,
    pub content_sha256: String,
    pub latest_mtime_ms: u64,
    pub total_bytes: u64,
    pub file_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSaveManifest {
    pub format: u8,
    pub game_id: String,
    pub game_name: String,
    pub content_sha256: String,
    pub latest_mtime_ms: u64,
    pub uploaded_at_ms: u64,
    pub total_bytes: u64,
    pub compressed_bytes: u64,
    pub file_count: usize,
    pub device_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_files: Option<std::collections::BTreeSet<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupInfo {
    pub game_id: String,
    pub created_at_ms: u64,
    pub original_latest_mtime_ms: u64,
    pub total_bytes: u64,
    pub compressed_bytes: u64,
    pub file_count: usize,
    pub content_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameRecord {
    pub game_id: String,
    pub name: String,
    pub steam_app_id: Option<u32>,
    #[serde(default)]
    pub shortcut_app_id: Option<u32>,
    #[serde(default)]
    pub alt_name: Option<String>,
    #[serde(default)]
    pub cover_path: Option<String>,
    #[serde(default)]
    pub install_dir: Option<String>,
    /// Starting directory for the picker only. Never a save destination.
    #[serde(default)]
    pub proton_prefix: Option<String>,
    pub source: SaveSourceKind,
    pub save_path: Option<String>,
    pub manual_path: Option<String>,
    pub candidate_paths: Vec<String>,
    pub local: Option<LocalSaveSummary>,
    pub remote: Option<RemoteSaveManifest>,
    pub backup: Option<BackupInfo>,
    pub planned_direction: SyncDirection,
    #[serde(default)]
    pub is_favorite: bool,
    #[serde(default)]
    pub is_hidden: bool,
    #[serde(default)]
    pub has_custom_name: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncOutcome {
    pub game_id: String,
    pub name: String,
    pub direction: SyncDirection,
    pub next_direction: SyncDirection,
    pub replaced: bool,
    pub backup_created: bool,
    pub local: Option<LocalSaveSummary>,
    pub remote: Option<RemoteSaveManifest>,
    pub backup: Option<BackupInfo>,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncAllReport {
    pub outcomes: Vec<SyncOutcome>,
    pub uploaded: usize,
    pub downloaded: usize,
    pub up_to_date: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CloudGameEntry {
    pub game_id: String,
    pub name: String,
    pub total_bytes: u64,
    pub compressed_bytes: u64,
    pub file_count: usize,
    pub latest_mtime_ms: u64,
    pub uploaded_at_ms: u64,
    pub device_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CloudStorageInfo {
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
    pub trashed_bytes: Option<u64>,
    pub savesync_used_bytes: u64,
    pub games: Vec<CloudGameEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthState {
    pub connected: bool,
    pub rclone_available: bool,
    pub auth_in_progress: bool,
    pub auth_url: Option<String>,
    pub auth_error: Option<String>,
    pub device_name: String,
    pub backups_dir: String,
    #[serde(default)]
    pub custom_backups_dir: Option<String>,
    #[serde(default)]
    pub game_roots: Vec<String>,
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub hidden_games: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomGameEntry {
    pub game_id: String,
    pub name: String,
    pub save_path: String,
    pub steam_app_id: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UserConfig {
    #[serde(default)]
    pub manual_paths: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub custom_games: Vec<CustomGameEntry>,
    #[serde(default)]
    pub game_roots: Vec<String>,
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub hidden_games: Vec<String>,
    #[serde(default)]
    pub backups_dir: Option<String>,
    #[serde(default)]
    pub custom_names: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub device_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedConfigBackup {
    pub format: u8,
    pub updated_at_ms: u64,
    pub updated_by: String,
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub hidden_games: Vec<String>,
    #[serde(default)]
    pub custom_names: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceConfigBackup {
    pub format: u8,
    pub profile_id: String,
    pub device_name: String,
    pub os: String,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub manual_paths: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub custom_games: Vec<CustomGameEntry>,
    #[serde(default)]
    pub game_roots: Vec<String>,
    #[serde(default)]
    pub backups_dir: Option<String>,
    #[serde(default)]
    pub favorites: Vec<String>,
    #[serde(default)]
    pub hidden_games: Vec<String>,
    #[serde(default)]
    pub custom_names: std::collections::BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CloudConfigOverview {
    pub current_os: String,
    pub current_device: String,
    pub current_profile_id: String,
    pub shared: Option<SharedConfigBackup>,
    pub profiles: Vec<DeviceConfigBackup>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConfigRestoreOutcome {
    pub ok: bool,
    pub mode: String,
    pub profile_name: String,
    pub manual_paths_count: usize,
    pub game_roots_count: usize,
    pub custom_games_count: usize,
    pub favorites_count: usize,
    pub hidden_count: usize,
    pub custom_names_count: usize,
    pub message: String,
}
