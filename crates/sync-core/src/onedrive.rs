use crate::config::{
    apply_device_profile, apply_shared_config, build_device_profile_id, current_os_tag, now_utc_ms,
    remove_if_exists, write_atomic, AppPaths,
};
use crate::model::{
    validate_game_id, CloudConfigOverview, CloudGameEntry, CloudStorageInfo, ConfigRestoreOutcome,
    DeviceConfigBackup, RemoteSaveManifest, SharedConfigBackup,
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

const SCOPES: &str = "Files.ReadWrite offline_access";
const REMOTE_NAME: &str = "savesync";
const REMOTE_ROOT: &str = "savesync:GameSaves/SaveSync/v1";
const REMOTE_CONFIG_ROOT: &str = "savesync:GameSaves/SaveSync/config";

fn err(msg: &str) -> io::Error {
    io::Error::other(msg)
}

pub fn find_rclone_bin() -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "rclone.exe"
    } else {
        "rclone"
    };
    let path = env::current_exe().ok()?.parent()?.join(exe_name);
    let meta = fs::symlink_metadata(&path).ok()?;
    (meta.is_file() && !crate::config::is_link(&meta)).then_some(path)
}

#[derive(Clone, Debug)]
pub struct OneDriveClient {
    rclone_bin: Option<PathBuf>,
    config_path: PathBuf,
    paths: AppPaths,
}

impl OneDriveClient {
    pub fn new(paths: &AppPaths) -> io::Result<Self> {
        let id = match fs::read_to_string(&paths.onedrive_id_path) {
            Ok(s) if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) => s,
            _ => {
                let mut bytes = [0_u8; 32];
                getrandom::fill(&mut bytes).map_err(|_| err("System randomness unavailable"))?;
                let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
                write_atomic(&paths.onedrive_id_path, hex.as_bytes())?;
                hex
            }
        };
        Ok(Self {
            rclone_bin: find_rclone_bin(),
            config_path: paths.rclone_dir.join(format!("{id}.conf")),
            paths: paths.clone(),
        })
    }

    pub fn rclone_available(&self) -> bool {
        self.rclone_bin.as_ref().is_some_and(|p| p.is_file())
    }

    pub fn connected(&self) -> bool {
        self.config_path.is_file()
    }

    fn manifest_cache_dir(&self) -> PathBuf {
        self.paths.staging_dir.join("remote_manifests")
    }

    fn config_cache_dir(&self) -> PathBuf {
        self.paths.staging_dir.join("cloud_config")
    }

    pub fn disconnect(&self) -> io::Result<()> {
        let _ = remove_if_exists(&self.paths.auth_url_path);
        let _ = remove_if_exists(&self.paths.auth_error_path);
        let _ = fs::remove_dir_all(self.manifest_cache_dir());
        let _ = fs::remove_dir_all(self.config_cache_dir());
        remove_if_exists(&self.config_path)
    }

    fn require_rclone(&self) -> io::Result<&PathBuf> {
        self.rclone_bin
            .as_ref()
            .filter(|p| p.is_file())
            .ok_or_else(|| err("Bundled rclone helper binary not found"))
    }

    fn command(&self, contimeout: &str, timeout: &str, retries: &str) -> io::Result<Command> {
        let bin = self.require_rclone()?;
        let mut cmd = Command::new(bin);
        for (k, _) in env::vars_os() {
            if k.to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("RCLONE_")
            {
                cmd.env_remove(k);
            }
        }
        cmd.arg("--config")
            .arg(&self.config_path)
            .args([
                "--ask-password=false",
                "--contimeout",
                contimeout,
                "--timeout",
                timeout,
                "--retries",
                retries,
                "--low-level-retries",
                retries,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        Ok(cmd)
    }

    pub fn authorize(&self, cancel: Option<&Arc<AtomicBool>>) -> io::Result<bool> {
        let _ = remove_if_exists(&self.paths.auth_url_path);
        let _ = remove_if_exists(&self.paths.auth_error_path);

        let mut cmd = self.command("10s", "20s", "1")?;
        let mut child = cmd
            .args([
                "authorize",
                "onedrive",
                "--auth-no-open-browser",
                "--onedrive-access-scopes",
                SCOPES,
            ])
            .stderr(Stdio::piped())
            .spawn()?;

        let (tx, rx) = mpsc::channel();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        for reader in [Box::new(stdout) as Box<dyn Read + Send>, Box::new(stderr)] {
            let tx = tx.clone();
            thread::spawn(move || {
                for line in BufReader::new(reader).lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);

        let deadline = Instant::now() + Duration::from_secs(180);
        let outcome = (|| -> io::Result<bool> {
            let mut token = None;
            let mut wrote_url = false;
            loop {
                if let Some(flag) = cancel {
                    if flag.load(Ordering::Relaxed) {
                        return Err(err("OneDrive sign-in was cancelled"));
                    }
                }
                if Instant::now() >= deadline {
                    return Err(err("OneDrive sign-in timed out"));
                }
                match rx.recv_timeout(Duration::from_millis(120)) {
                    Ok(line) => {
                        if !wrote_url {
                            if let Some(url) = extract_auth_url(&line) {
                                write_atomic(&self.paths.auth_url_path, url.as_bytes())?;
                                wrote_url = true;
                            }
                        }
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(line.trim()) {
                            if json["access_token"].as_str().is_some()
                                && json["refresh_token"].as_str().is_some()
                            {
                                token = Some(json);
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            if !child.wait()?.success() {
                return Err(err("Microsoft sign-in did not complete"));
            }
            let token =
                token.ok_or_else(|| err("rclone did not return a valid OneDrive OAuth token"))?;
            self.install_config(&token)
        })();

        let _ = child.kill();
        let _ = child.wait();
        let _ = remove_if_exists(&self.paths.auth_url_path);
        if let Err(ref e) = outcome {
            let _ = write_atomic(&self.paths.auth_error_path, e.to_string().as_bytes());
        }
        outcome
    }

    fn install_config(&self, token: &serde_json::Value) -> io::Result<bool> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct DriveIdentity {
            id: String,
            drive_type: String,
        }

        let access = token["access_token"]
            .as_str()
            .ok_or_else(|| err("Missing access token"))?;
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| err("Failed to initialize HTTP client"))?;
        let resp = client
            .get("https://graph.microsoft.com/v1.0/me/drive")
            .bearer_auth(access)
            .send()
            .map_err(|_| err("Could not verify Microsoft OneDrive account"))?;
        if !resp.status().is_success() {
            return Err(err("Microsoft rejected OneDrive verification"));
        }
        let mut bytes = Vec::new();
        resp.take(32_769).read_to_end(&mut bytes)?;
        let drive: DriveIdentity = serde_json::from_slice(&bytes)?;
        if drive.drive_type != "personal"
            || drive.id.is_empty()
            || !drive.id.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(err("Please use a personal Microsoft OneDrive account"));
        }
        let drive_id = drive.id.to_ascii_lowercase();
        let changed = fs::read_to_string(&self.config_path).ok().is_none_or(|old| {
            !old.lines()
                .any(|l| l.strip_prefix("drive_id = ") == Some(drive_id.as_str()))
        });
        let content = format!(
            "[{REMOTE_NAME}]\ntype = onedrive\ndrive_id = {drive_id}\ndrive_type = personal\naccess_scopes = {SCOPES}\ntoken = {}\n",
            serde_json::to_string(token)?
        );
        write_atomic(&self.config_path, content.as_bytes())?;
        Ok(changed)
    }

    fn read_cmd(&self, args: &[&str], limit: usize, missing_is_empty: bool) -> io::Result<Vec<u8>> {
        let mut child = self.command("8s", "25s", "1")?.args(args).spawn()?;
        let mut out = Vec::new();
        let pipe = child.stdout.take().unwrap();
        let res = pipe.take((limit + 1) as u64).read_to_end(&mut out);
        if res.is_err() || out.len() > limit {
            let _ = child.kill();
        }
        let status = child.wait()?;
        res?;
        if out.len() > limit {
            return Err(err("OneDrive response exceeded limit"));
        }
        if missing_is_empty && matches!(status.code(), Some(3 | 4)) {
            return Ok(b"[]".to_vec());
        }
        if !status.success() {
            return Err(err("OneDrive request failed"));
        }
        Ok(out)
    }

    fn rcat_bytes(&self, remote_path: &str, bytes: &[u8]) -> io::Result<()> {
        let mut child = self
            .command("10s", "30s", "2")?
            .args([
                "rcat",
                remote_path,
                "--size",
                &bytes.len().to_string(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let written = child.stdin.take().unwrap().write_all(bytes);
        let status = child.wait()?;
        written?;
        if !status.success() {
            return Err(err("Failed to write file to OneDrive"));
        }
        Ok(())
    }

    pub fn list_remote_manifests(&self) -> io::Result<BTreeMap<String, RemoteSaveManifest>> {
        if !self.connected() {
            return Ok(BTreeMap::new());
        }
        let cache_dir = self.manifest_cache_dir();
        fs::create_dir_all(&cache_dir)?;

        let status = self
            .command("8s", "30s", "1")?
            .args([
                "sync",
                REMOTE_ROOT,
                &cache_dir.to_string_lossy(),
                "--max-transfer", "32M",
                "--cutoff-mode", "hard",
                "--include",
                "/*/manifest.json",
                "--max-depth",
                "2",
                "--transfers",
                "8",
                "--checkers",
                "8",
            ])
            .stdout(Stdio::null())
            .status()?;

        if status.code() == Some(3) {
            let _ = fs::remove_dir_all(&cache_dir);
            return Ok(BTreeMap::new());
        }
        if !status.success() {
            return Err(err("OneDrive manifest sync failed"));
        }

        let mut out = BTreeMap::new();
        for entry in fs::read_dir(&cache_dir)? {
            let entry = entry?;
            if !entry.path().is_dir() {
                continue;
            }
            let game_id = entry.file_name().to_string_lossy().to_string();
            if validate_game_id(&game_id).is_err() {
                continue;
            }
            let manifest_file = entry.path().join("manifest.json");
            if !manifest_file.try_exists()? { continue; }
            let bytes = fs::read(&manifest_file)?;
            let m: RemoteSaveManifest = serde_json::from_slice(&bytes)?;
            if m.game_id != game_id || bytes.len() > 256 * 1024 {
                return Err(err("Invalid cloud manifest"));
            }
            out.insert(game_id, m);
        }
        Ok(out)
    }

    pub fn get_remote_manifest(&self, game_id: &str) -> io::Result<Option<RemoteSaveManifest>> {
        validate_game_id(game_id)?;
        let path = format!("{REMOTE_ROOT}/{game_id}/manifest.json");
        match self.read_cmd(&["cat", &path], 256 * 1024, true) {
            Ok(bytes) => {
                if bytes == b"[]" {
                    return Ok(None);
                }
                match serde_json::from_slice::<RemoteSaveManifest>(&bytes) {
                    Ok(m) if m.game_id == game_id => {
                        let cache_file = self.manifest_cache_dir().join(game_id).join("manifest.json");
                        let _ = write_atomic(&cache_file, &bytes);
                        Ok(Some(m))
                    }
                    _ => Err(err("Invalid cloud manifest")),
                }
            }
            Err(e) => Err(e),
        }
    }

    pub fn upload_snapshot(
        &self,
        game_id: &str,
        archive_path: &Path,
        manifest: &RemoteSaveManifest,
    ) -> io::Result<()> {
        validate_game_id(game_id)?;
        let manifest_bytes = serde_json::to_vec(manifest)?;
        if manifest_bytes.len() > 256 * 1024 { return Err(err("File selection too large")); }
        let remote_archive = format!("{REMOTE_ROOT}/{game_id}/snapshot.tar.gz");
        let status = self
            .command("10s", "120s", "2")?
            .args(["copyto"])
            .arg(archive_path)
            .arg(&remote_archive)
            .stdout(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(err("Failed to upload save archive to OneDrive"));
        }

        let remote_manifest = format!("{REMOTE_ROOT}/{game_id}/manifest.json");
        self.rcat_bytes(&remote_manifest, &manifest_bytes)
            .map_err(|_| err("Failed to write cloud save manifest"))?;
        let cache_file = self.manifest_cache_dir().join(game_id).join("manifest.json");
        let _ = write_atomic(&cache_file, &manifest_bytes);
        Ok(())
    }

    pub fn download_snapshot(&self, game_id: &str, dest_archive: &Path) -> io::Result<()> {
        validate_game_id(game_id)?;
        if let Some(parent) = dest_archive.parent() {
            fs::create_dir_all(parent)?;
        }
        let remote_archive = format!("{REMOTE_ROOT}/{game_id}/snapshot.tar.gz");
        let status = self
            .command("10s", "120s", "2")?
            // Single-file copyto rejects filters such as --max-size.
            .args(["copyto", "--max-transfer", "576M", "--cutoff-mode", "hard", &remote_archive])
            .arg(dest_archive)
            .stdout(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(match status.code() {
                Some(3 | 4) => err("Save archive missing on OneDrive"),
                Some(8) => err("Save download exceeds the 576 MiB limit"),
                Some(code) => io::Error::other(format!("OneDrive download failed (rclone {code})")),
                None => err("OneDrive download interrupted"),
            });
        }
        let meta = fs::symlink_metadata(dest_archive)?;
        if !meta.is_file() || crate::config::is_link(&meta) || meta.len() > 576 * 1024 * 1024 {
            return Err(err("Invalid or oversized OneDrive archive"));
        }
        Ok(())
    }

    pub fn delete_cloud_game(&self, game_id: &str) -> io::Result<()> {
        validate_game_id(game_id)?;
        let folder = format!("{REMOTE_ROOT}/{game_id}");
        let status = self
            .command("10s", "45s", "1")?
            .args(["purge", &folder])
            .stdout(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(err("Failed to delete cloud save folder from OneDrive"));
        }
        let _ = fs::remove_dir_all(self.manifest_cache_dir().join(game_id));
        Ok(())
    }

    pub fn cloud_storage_info(&self) -> io::Result<CloudStorageInfo> {
        #[derive(Deserialize)]
        struct AboutJson {
            total: Option<u64>,
            used: Option<u64>,
            free: Option<u64>,
            trashed: Option<u64>,
        }

        let about_raw = self.read_cmd(&["about", &format!("{REMOTE_NAME}:"), "--json"], 65_536, false)?;
        let about: AboutJson = serde_json::from_slice(&about_raw)
            .map_err(|_| err("Invalid OneDrive storage quota response"))?;
        let manifests = self.list_remote_manifests()?;
        let mut games: Vec<CloudGameEntry> = manifests
            .into_values()
            .map(|m| CloudGameEntry {
                game_id: m.game_id,
                name: m.game_name,
                total_bytes: m.total_bytes,
                compressed_bytes: m.compressed_bytes,
                file_count: m.file_count,
                latest_mtime_ms: m.latest_mtime_ms,
                uploaded_at_ms: m.uploaded_at_ms,
                device_name: m.device_name,
            })
            .collect();
        games.sort_by(|a, b| b.compressed_bytes.cmp(&a.compressed_bytes));
        let savesync_used_bytes: u64 = games.iter().map(|g| g.compressed_bytes).sum();

        Ok(CloudStorageInfo {
            total_bytes: about.total,
            used_bytes: about.used,
            free_bytes: about.free,
            trashed_bytes: about.trashed,
            savesync_used_bytes,
            games,
        })
    }

    pub fn backup_config_to_cloud(&self) -> io::Result<DeviceConfigBackup> {
        if !self.connected() {
            return Err(err("Connect OneDrive first"));
        }
        let cfg = self.paths.load_config()?;
        let device_name = self.paths.device_name();
        let os = current_os_tag().to_owned();
        let profile_id = build_device_profile_id(&os, &device_name);
        let updated_at_ms = now_utc_ms();

        let profile = DeviceConfigBackup {
            format: 1,
            profile_id: profile_id.clone(),
            device_name: device_name.clone(),
            os,
            updated_at_ms,
            manual_paths: cfg.manual_paths,
            custom_games: cfg.custom_games,
            game_roots: cfg.game_roots,
            backups_dir: cfg.backups_dir,
            favorites: cfg.favorites.clone(),
            hidden_games: cfg.hidden_games.clone(),
            custom_names: cfg.custom_names.clone(),
        };
        let shared = SharedConfigBackup {
            format: 1,
            updated_at_ms,
            updated_by: device_name,
            favorites: cfg.favorites,
            hidden_games: cfg.hidden_games,
            custom_names: cfg.custom_names,
        };

        let profile_bytes = serde_json::to_vec_pretty(&profile)?;
        let shared_bytes = serde_json::to_vec_pretty(&shared)?;

        self.rcat_bytes(
            &format!("{REMOTE_CONFIG_ROOT}/profiles/{profile_id}.json"),
            &profile_bytes,
        )?;
        self.rcat_bytes(&format!("{REMOTE_CONFIG_ROOT}/shared.json"), &shared_bytes)?;

        let cache = self.config_cache_dir();
        let _ = write_atomic(&cache.join("shared.json"), &shared_bytes);
        let _ = write_atomic(
            &cache.join("profiles").join(format!("{profile_id}.json")),
            &profile_bytes,
        );
        Ok(profile)
    }

    pub fn list_cloud_configs(&self) -> io::Result<CloudConfigOverview> {
        let current_os = current_os_tag().to_owned();
        let current_device = self.paths.device_name();
        let current_profile_id = build_device_profile_id(&current_os, &current_device);

        if !self.connected() {
            return Ok(CloudConfigOverview {
                current_os,
                current_device,
                current_profile_id,
                shared: None,
                profiles: Vec::new(),
            });
        }

        let cache = self.config_cache_dir();
        fs::create_dir_all(&cache)?;

        let status = self
            .command("8s", "30s", "1")?
            .args([
                "sync",
                REMOTE_CONFIG_ROOT,
                &cache.to_string_lossy(),
                "--max-transfer", "32M",
                "--cutoff-mode", "hard",
                "--include",
                "*.json",
                "--max-depth",
                "2",
                "--transfers",
                "4",
                "--checkers",
                "4",
            ])
            .stdout(Stdio::null())
            .status()?;

        if status.code() == Some(3) {
            let _ = fs::remove_dir_all(&cache);
            return Ok(CloudConfigOverview {
                current_os,
                current_device,
                current_profile_id,
                shared: None,
                profiles: Vec::new(),
            });
        }
        if !status.success() {
            return Err(err("Failed to read configuration backups from OneDrive"));
        }

        let shared = fs::read(cache.join("shared.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<SharedConfigBackup>(&b).ok());

        let mut profiles = Vec::new();
        if let Ok(entries) = fs::read_dir(cache.join("profiles")) {
            for e in entries.flatten() {
                if !e.path().is_file() {
                    continue;
                }
                if e.path().extension().and_then(|s| s.to_str()) != Some("json") {
                    continue;
                }
                if let Ok(bytes) = fs::read(e.path()) {
                    if let Ok(prof) = serde_json::from_slice::<DeviceConfigBackup>(&bytes) {
                        if validate_game_id(&prof.profile_id).is_ok() {
                            profiles.push(prof);
                        }
                    }
                }
            }
        }
        profiles.sort_by(|a, b| b.updated_at_ms.cmp(&a.updated_at_ms));

        Ok(CloudConfigOverview {
            current_os,
            current_device,
            current_profile_id,
            shared,
            profiles,
        })
    }

    pub fn restore_config_from_cloud(
        &self,
        profile_id: Option<&str>,
        shared_only: bool,
    ) -> io::Result<ConfigRestoreOutcome> {
        if !self.connected() {
            return Err(err("Connect OneDrive first"));
        }
        if let Some(pid) = profile_id {
            validate_game_id(pid)?;
        }
        let overview = self.list_cloud_configs()?;
        let mut local = self.paths.load_config()?;

        let outcome = if shared_only {
            let shared = overview
                .shared
                .or_else(|| {
                    overview
                        .profiles
                        .first()
                        .map(|p| SharedConfigBackup {
                            format: p.format,
                            updated_at_ms: p.updated_at_ms,
                            updated_by: p.device_name.clone(),
                            favorites: p.favorites.clone(),
                            hidden_games: p.hidden_games.clone(),
                            custom_names: p.custom_names.clone(),
                        })
                })
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotFound,
                        "No configuration backup found on OneDrive",
                    )
                })?;
            apply_shared_config(&mut local, &shared)
        } else {
            let profile = if let Some(pid) = profile_id {
                overview
                    .profiles
                    .iter()
                    .find(|p| p.profile_id == pid)
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::NotFound, "Requested profile backup not found")
                    })?
            } else {
                overview
                    .profiles
                    .iter()
                    .find(|p| p.os.eq_ignore_ascii_case(&overview.current_os))
                    .or_else(|| overview.profiles.first())
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::NotFound,
                            "No configuration backup found on OneDrive",
                        )
                    })?
            };
            apply_device_profile(&mut local, profile, &overview.current_os)
        };

        self.paths.save_config(&local)?;
        Ok(outcome)
    }
}

fn extract_auth_url(line: &str) -> Option<&str> {
    line.split_whitespace().find(|word| {
        word.starts_with("http://127.0.0.1:53682/auth?")
            && word["http://127.0.0.1:53682/auth?".len()..].starts_with("state=")
    })
}
