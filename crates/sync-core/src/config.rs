use crate::model::{
    sanitize_slug, validate_game_id, ConfigRestoreOutcome, CustomGameEntry, DeviceConfigBackup,
    SharedConfigBackup, UserConfig,
};
use std::{
    env,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub(crate) discover_emulators: bool,
    pub data_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub locks_dir: PathBuf,
    pub config_path: PathBuf,
    pub rclone_dir: PathBuf,
    pub covers_dir: PathBuf,
    pub onedrive_id_path: PathBuf,
    pub auth_url_path: PathBuf,
    pub auth_error_path: PathBuf,
    pub staging_dir: PathBuf,
}

impl AppPaths {
    pub fn discover() -> io::Result<Self> {
        let data_dir = if let Some(override_dir) = env::var_os("SAVESYNC_DATA_DIR") {
            PathBuf::from(override_dir)
        } else {
            default_data_dir()?
        };
        let mut paths = Self::from_root(data_dir)?;
        paths.discover_emulators = true;
        Ok(paths)
    }

    pub fn from_root(data_dir: PathBuf) -> io::Result<Self> {
        ensure_private_dir(&data_dir)?;
        let config_path = data_dir.join("config.json");
        let default_backups_dir = data_dir.join("backups");
        let mut backups_dir = default_backups_dir.clone();
        if let Ok(bytes) = fs::read(&config_path) {
            if let Ok(cfg) = serde_json::from_slice::<UserConfig>(&bytes) {
                if let Some(custom_dir) = cfg.backups_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    let cand = PathBuf::from(custom_dir);
                    if ensure_private_dir(&cand).is_ok() {
                        backups_dir = cand;
                    }
                }
            }
        }
        let locks_dir = data_dir.join("locks");
        let rclone_dir = data_dir.join("rclone");
        let covers_dir = data_dir.join("covers");
        let staging_dir = data_dir.join("staging");
        ensure_private_dir(&backups_dir)?;
        ensure_private_dir(&locks_dir)?;
        ensure_private_dir(&rclone_dir)?;
        ensure_private_dir(&covers_dir)?;
        ensure_private_dir(&staging_dir)?;
        Ok(Self {
            discover_emulators: false,
            config_path,
            onedrive_id_path: data_dir.join("onedrive-id"),
            auth_url_path: data_dir.join("auth-url"),
            auth_error_path: data_dir.join("auth-error"),
            data_dir,
            backups_dir,
            locks_dir,
            rclone_dir,
            covers_dir,
            staging_dir,
        })
    }

    pub fn load_config(&self) -> io::Result<UserConfig> {
        match fs::read(&self.config_path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(UserConfig::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save_config(&self, cfg: &UserConfig) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(cfg)?;
        write_atomic(&self.config_path, &bytes)
    }

    pub(crate) fn validate_save_path(&self, path: &Path) -> io::Result<()> {
        let denied = || io::Error::new(io::ErrorKind::InvalidInput, "Choose a dedicated game save folder");
        if !path.is_absolute() || path.components().any(|c| c == std::path::Component::ParentDir) {
            return Err(denied());
        }
        // Resolve existing ancestors even when downloading the first save.
        let mut base = path;
        while !base.try_exists()? {
            base = base.parent().ok_or_else(denied)?;
        }
        let resolved = fs::canonicalize(base)?.join(path.strip_prefix(base).map_err(|_| denied())?);
        if resolved.parent().is_none() || is_link(&fs::symlink_metadata(base)?) {
            return Err(denied());
        }
        let normalize = |p: &Path| {
            if cfg!(windows) {
                PathBuf::from(clean_root_string(p).to_lowercase())
            } else {
                p.to_owned()
            }
        };
        let target = normalize(&resolved);
        if target.parent().is_none() {
            return Err(denied());
        }
        for dir in [&self.data_dir, &self.backups_dir] {
            let protected = normalize(&fs::canonicalize(dir)?);
            if target.starts_with(&protected) || protected.starts_with(&target) {
                return Err(denied());
            }
        }
        let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        if let Some(home) = env::var_os(home_var).and_then(|h| fs::canonicalize(h).ok()) {
            let home = normalize(&home);
            if home.starts_with(&target) || target == home.join(".config") {
                return Err(denied());
            }
        }
        for part in target.iter() {
            if matches!(part.to_str(), Some(".ssh" | ".gnupg" | "autostart" | "startup" | "system32")) {
                return Err(denied());
            }
        }
        Ok(())
    }

    pub fn set_manual_path(&self, game_id: &str, save_path: &Path) -> io::Result<UserConfig> {
        validate_game_id(game_id)?;
        let mut cfg = self.load_config()?;
        self.validate_save_path(save_path)?;
        crate::eden::validate_title_folder(game_id,save_path)?;
        crate::emulators::validate(self,game_id,save_path)?;
        let normalized = save_path.to_string_lossy().to_string();
        if let Some(custom) = cfg.custom_games.iter_mut().find(|c| c.game_id == game_id) {
            custom.save_path = normalized;
        } else {
            cfg.manual_paths.insert(game_id.to_owned(), normalized);
        }
        self.save_config(&cfg)?;
        Ok(cfg)
    }

    pub fn clear_manual_path(&self, game_id: &str) -> io::Result<UserConfig> {
        validate_game_id(game_id)?;
        let mut cfg = self.load_config()?;
        cfg.manual_paths.remove(game_id);
        self.save_config(&cfg)?;
        Ok(cfg)
    }

    pub fn add_or_update_custom_game(&self, entry: CustomGameEntry) -> io::Result<UserConfig> {
        validate_game_id(&entry.game_id)?;
        if !entry.save_path.is_empty() {
            self.validate_save_path(Path::new(&entry.save_path))?;
        }
        let mut cfg = self.load_config()?;
        if let Some(existing) = cfg
            .custom_games
            .iter_mut()
            .find(|c| c.game_id == entry.game_id)
        {
            *existing = entry;
        } else {
            cfg.custom_games.push(entry);
        }
        self.save_config(&cfg)?;
        Ok(cfg)
    }

    pub fn remove_custom_game(&self, game_id: &str) -> io::Result<UserConfig> {
        validate_game_id(game_id)?;
        let mut cfg = self.load_config()?;
        cfg.custom_games.retain(|c| c.game_id != game_id);
        cfg.manual_paths.remove(game_id);
        self.save_config(&cfg)?;
        Ok(cfg)
    }

    pub fn game_roots(&self) -> io::Result<Vec<String>> {
        Ok(self.load_config()?.game_roots)
    }

    pub fn add_game_root(&self, dir: &Path) -> io::Result<UserConfig> {
        if !dir.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Selected game folder does not exist or is not a directory",
            ));
        }
        let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let normalized = clean_root_string(&canon);
        let mut cfg = self.load_config()?;
        let exists = cfg.game_roots.iter().any(|existing| {
            if cfg!(windows) {
                existing.eq_ignore_ascii_case(&normalized)
            } else {
                existing == &normalized
            }
        });
        if !exists {
            cfg.game_roots.push(normalized);
            self.save_config(&cfg)?;
        }
        Ok(cfg)
    }

    pub fn remove_game_root(&self, dir: &str) -> io::Result<UserConfig> {
        let mut cfg = self.load_config()?;
        let clean = dir.trim();
        cfg.game_roots.retain(|existing| {
            if cfg!(windows) {
                !existing.eq_ignore_ascii_case(clean)
            } else {
                existing != clean
            }
        });
        self.save_config(&cfg)?;
        Ok(cfg)
    }

    pub fn favorites(&self) -> io::Result<Vec<String>> {
        Ok(self.load_config()?.favorites)
    }

    pub fn hidden_games(&self) -> io::Result<Vec<String>> {
        Ok(self.load_config()?.hidden_games)
    }

    pub fn toggle_favorite(&self, game_id: &str) -> io::Result<bool> {
        validate_game_id(game_id)?;
        let mut cfg = self.load_config()?;
        let added = if let Some(pos) = cfg.favorites.iter().position(|id| id == game_id) {
            cfg.favorites.remove(pos);
            false
        } else {
            cfg.favorites.push(game_id.to_owned());
            true
        };
        self.save_config(&cfg)?;
        Ok(added)
    }

    pub fn set_hidden(&self, game_id: &str, hidden: bool) -> io::Result<UserConfig> {
        validate_game_id(game_id)?;
        let mut cfg = self.load_config()?;
        cfg.hidden_games.retain(|id| id != game_id);
        if hidden {
            cfg.hidden_games.push(game_id.to_owned());
        }
        self.save_config(&cfg)?;
        Ok(cfg)
    }

    pub fn custom_backups_dir(&self) -> io::Result<Option<String>> {
        Ok(self
            .load_config()?
            .backups_dir
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()))
    }

    pub fn set_backups_dir(&self, dir: &Path) -> io::Result<UserConfig> {
        if !dir.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Selected backups folder does not exist or is not a directory",
            ));
        }
        ensure_private_dir(dir)?;
        let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let normalized = clean_root_string(&canon);
        let mut cfg = self.load_config()?;
        cfg.backups_dir = Some(normalized);
        self.save_config(&cfg)?;
        Ok(cfg)
    }

    pub fn clear_backups_dir(&self) -> io::Result<UserConfig> {
        let mut cfg = self.load_config()?;
        cfg.backups_dir = None;
        self.save_config(&cfg)?;
        Ok(cfg)
    }

    pub fn set_custom_name(&self, game_id: &str, name: &str) -> io::Result<UserConfig> {
        validate_game_id(game_id)?;
        let trimmed = name.trim();
        let mut cfg = self.load_config()?;
        if trimmed.is_empty() {
            cfg.custom_names.remove(game_id);
        } else {
            cfg.custom_names
                .insert(game_id.to_owned(), trimmed.to_owned());
            if let Some(custom) = cfg.custom_games.iter_mut().find(|c| c.game_id == game_id) {
                custom.name = trimmed.to_owned();
            }
        }
        self.save_config(&cfg)?;
        Ok(cfg)
    }

    pub fn device_name(&self) -> String {
        if let Ok(cfg) = self.load_config() {
            if let Some(name) = cfg.device_name {
                let clean = name.trim();
                if !clean.is_empty() {
                    return clean.to_owned();
                }
            }
        }
        detect_hostname()
    }
}

pub fn current_os_tag() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else {
        "linux"
    }
}

pub fn build_device_profile_id(os: &str, device_name: &str) -> String {
    let os_clean = if os.eq_ignore_ascii_case("windows") {
        "win"
    } else {
        "deck"
    };
    sanitize_slug(os_clean, device_name)
}

pub fn apply_shared_config(
    local: &mut UserConfig,
    shared: &SharedConfigBackup,
) -> ConfigRestoreOutcome {
    local.favorites = shared.favorites.clone();
    local.hidden_games = shared.hidden_games.clone();
    local.custom_names = shared.custom_names.clone();
    ConfigRestoreOutcome {
        ok: true,
        mode: "shared_only".to_owned(),
        profile_name: shared.updated_by.clone(),
        manual_paths_count: 0,
        game_roots_count: 0,
        custom_games_count: 0,
        favorites_count: local.favorites.len(),
        hidden_count: local.hidden_games.len(),
        custom_names_count: local.custom_names.len(),
        message: format!(
            "Restored shared preferences from {} ({} favorites, {} hidden, {} renamed)",
            shared.updated_by,
            local.favorites.len(),
            local.hidden_games.len(),
            local.custom_names.len(),
        ),
    }
}

pub fn apply_device_profile(
    local: &mut UserConfig,
    profile: &DeviceConfigBackup,
    _current_os: &str,
) -> ConfigRestoreOutcome {
    // An OS match does not authorize a remote profile to choose local paths.
    apply_shared_config(local, &SharedConfigBackup {
        format: profile.format,
        updated_at_ms: profile.updated_at_ms,
        updated_by: profile.device_name.clone(),
        favorites: profile.favorites.clone(),
        hidden_games: profile.hidden_games.clone(),
        custom_names: profile.custom_names.clone(),
    })
}

pub fn detect_hostname() -> String {
    if let Some(h) = env::var_os("COMPUTERNAME")
        .or_else(|| env::var_os("HOSTNAME"))
        .and_then(|v| v.into_string().ok())
    {
        let clean = h.trim().to_owned();
        if !clean.is_empty() {
            return clean;
        }
    }
    if let Ok(raw) = fs::read_to_string("/etc/hostname") {
        let clean = raw.trim().to_owned();
        if !clean.is_empty() {
            return clean;
        }
    }
    if cfg!(windows) {
        "Windows-PC".to_owned()
    } else {
        "SteamDeck".to_owned()
    }
}

fn default_data_dir() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("LOCALAPPDATA is unavailable"))?;
    #[cfg(not(windows))]
    let base = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(".config"))
        })
        .unwrap_or_else(|| PathBuf::from("/home/deck/.config"));
    Ok(base.join("SaveSync"))
}

pub fn ensure_private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    if is_link(&fs::symlink_metadata(path)?) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Linked private directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

pub fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        fs::File::open(path)?.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).map_err(|_| io::Error::other("randomness unavailable"))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "tmp".to_owned());
    let temp = path.with_file_name(format!(".{name}.{:016x}.tmp", u64::from_ne_bytes(random)));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&temp)?;
    let res = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if res.is_err() {
        let _ = fs::remove_file(&temp);
    }
    res
}

pub fn remove_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        res => res,
    }
}

pub fn now_utc_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0)
}

fn clean_root_string(path: &Path) -> String {
    let raw = path.to_string_lossy().to_string();
    #[cfg(windows)]
    let raw = raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_owned();
    let trimmed = raw.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        raw
    } else if cfg!(windows) && trimmed.len() == 2 && trimmed.ends_with(':') {
        format!("{trimmed}\\")
    } else {
        trimmed.to_owned()
    }
}
