use savesync_core::backup::delete_backup;
use savesync_core::config::{now_utc_ms, remove_if_exists, AppPaths};
use savesync_core::covers::{build_http_client, ensure_cover_cached, refresh_single_cover};
use savesync_core::discovery::discover_games;
use savesync_core::manifest::SaveManifest;
use savesync_core::model::{
    sanitize_custom_game_id, validate_game_id, AuthState, CustomGameEntry, GameRecord,
    SaveSourceKind, SyncDirection, SyncMode,
};
use savesync_core::onedrive::OneDriveClient;
use savesync_core::steam::SteamEnvironment;
use savesync_core::sync::{restore_game_backup, sync_all_games, sync_single_game};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::PathBuf,
    process,
};

#[derive(Serialize)]
struct ErrorPayload {
    error: String,
}

#[derive(Serialize)]
struct OkPayload {
    ok: bool,
    message: String,
}

fn flag_val(args: &[String], flag: &str) -> Option<String> {
    let mut i = 0;
    while i + 1 < args.len() {
        if args[i] == flag {
            return Some(args[i + 1].clone());
        }
        i += 1;
    }
    None
}

fn require_flag(args: &[String], flag: &str) -> io::Result<String> {
    flag_val(args, flag).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Missing required flag {flag}"),
        )
    })
}

fn run(args: &[String]) -> io::Result<serde_json::Value> {
    let cmd = args.first().map(String::as_str).unwrap_or("status");
    let paths = AppPaths::discover()?;
    let drive = OneDriveClient::new(&paths)?;

    if env::var_os("SAVESYNC_STREAM").is_some(){savesync_core::activity::enable_stream();}
    match cmd {
        "activity"=>Ok(serde_json::to_value(savesync_core::activity::recent(&paths))?),
        "status" => {
            let auth_url = fs::read_to_string(&paths.auth_url_path)
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            let auth_error = fs::read_to_string(&paths.auth_error_path)
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            let state = AuthState {
                connected: drive.connected(),
                rclone_available: drive.rclone_available(),
                auth_in_progress: auth_url.is_some(),
                auth_url,
                auth_error,
                device_name: paths.device_name(),
                backups_dir: paths.backups_dir.to_string_lossy().to_string(),
                custom_backups_dir: paths.custom_backups_dir().unwrap_or(None),
                game_roots: paths.game_roots().unwrap_or_default(),
                favorites: paths.favorites().unwrap_or_default(),
                hidden_games: paths.hidden_games().unwrap_or_default(),
            };
            Ok(serde_json::to_value(state)?)
        }
        "auth" => {
            let changed = drive.authorize(None)?;
            Ok(serde_json::to_value(OkPayload {
                ok: true,
                message: if changed {
                    "Connected new OneDrive account".to_owned()
                } else {
                    "OneDrive account verified".to_owned()
                },
            })?)
        }
        "disconnect" => {
            drive.disconnect()?;
            Ok(serde_json::to_value(OkPayload {
                ok: true,
                message: "Disconnected from OneDrive".to_owned(),
            })?)
        }
        "clear-auth-files" => {
            let _ = remove_if_exists(&paths.auth_url_path);
            let _ = remove_if_exists(&paths.auth_error_path);
            Ok(serde_json::to_value(OkPayload {
                ok: true,
                message: "Cleared auth state".to_owned(),
            })?)
        }
        "auto-settings" => {
            use savesync_core::automatic::Preferences;
            if args.iter().any(|a|a=="--save"){
                let prefs:Preferences=serde_json::from_reader(io::stdin().lock())?;
                prefs.save(&paths)?;
            }
            Ok(serde_json::to_value(Preferences::load(&paths)?)?)
        }
        "scan" => {
            let manifest = SaveManifest::load_default();
            let steam = SteamEnvironment::discover();
            let games = match flag_val(args,"--background"){
                Some(flag)=>savesync_core::discovery::background_games(&paths,&manifest,&steam,&drive,flag=="compare")?,
                None=>savesync_core::discovery::scan_games(&paths,&manifest,&steam,&drive)?,
            };
            Ok(serde_json::to_value(games)?)
        }
        "files" | "set-files" => {
            let id = require_flag(args,"--game")?;
            let dir = PathBuf::from(require_flag(args,"--save-path")?);
            if cmd == "set-files" {
                let selected = serde_json::from_reader(io::stdin().lock())?;
                savesync_core::sync::set_selection(&paths,&id,&dir,selected)?;
                return Ok(serde_json::json!({"ok": true}));
            }
            let (files,selected) = savesync_core::sync::file_choices(&paths,&id,&dir)?;
            Ok(serde_json::json!({"files": files,"selected": selected}))
        }
        "sync" => {
            if !drive.connected() {
                return Err(io::Error::other("Connect OneDrive first"));
            }
            let game_id = require_flag(args, "--game")?;
            validate_game_id(&game_id)?;
            let mode = match flag_val(args, "--mode").as_deref() {
                Some("upload" | "force_upload") => SyncMode::ForceUpload,
                Some("download" | "force_download") => SyncMode::ForceDownload,
                _ => SyncMode::Auto,
            };
            let rec = if let Some(sp) = flag_val(args, "--save-path").filter(|s| !s.trim().is_empty()) {
                let remote = if flag_val(args,"--automatic").is_some(){None}else{drive.get_remote_manifest(&game_id)?};
                let name = flag_val(args, "--name")
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| remote.as_ref().map(|r| r.game_name.clone()))
                    .unwrap_or_else(|| game_id.clone());
                GameRecord {
                    game_id: game_id.clone(),
                    name,
                    steam_app_id: game_id.strip_prefix("steam_").and_then(|s| s.parse::<u32>().ok()),
                    shortcut_app_id: None,
                    alt_name: None,
                    cover_path: None,
                    install_dir: None,
                    proton_prefix: None,
                    source: SaveSourceKind::ManualOverride,
                    save_path: Some(sp),
                    manual_path: None,
                    candidate_paths: Vec::new(),
                    local: None,
                    remote,
                    backup: None,
                    planned_direction: match flag_val(args, "--expected").as_deref() {
                        Some("upload") => SyncDirection::Upload,
                        Some("download") => SyncDirection::Download,
                        _ => SyncDirection::UpToDate,
                    },
                    is_favorite: false,
                    is_hidden: false,
                    has_custom_name: false,
                }
            } else {
                let manifest = SaveManifest::load_default();
                let steam = SteamEnvironment::discover();
                let remote = drive.list_remote_manifests()?;
                let games = discover_games(&paths, &manifest, &steam, &remote)?;
                games
                    .into_iter()
                    .find(|g| g.game_id == game_id)
                    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Game not found"))?
            };
            let outcome = savesync_core::activity::track(&paths,&rec.game_id,&rec.name,flag_val(args,"--automatic").is_some(),false,||if let Some(event)=flag_val(args,"--automatic"){
                let blocked=paths.data_dir.join("game.active");
                savesync_core::sync::unattended(&paths,&drive,&rec,event=="exit",||matches!(blocked.try_exists(),Ok(false)))
            } else { sync_single_game(&paths, &drive, &rec, mode) })?;
            Ok(serde_json::to_value(outcome)?)
        }
        "sync-all" => {
            if !drive.connected() {
                return Err(io::Error::other("Connect OneDrive first"));
            }
            let favs_only = args.iter().any(|a| a == "--favorites-only");
            let manifest = SaveManifest::load_default();
            let steam = SteamEnvironment::discover();
            let remote = drive.list_remote_manifests()?;
            let mut games = discover_games(&paths, &manifest, &steam, &remote)?;
            if favs_only {
                games.retain(|g| g.is_favorite && !g.is_hidden);
            }
            let report = sync_all_games(&paths, &drive, &games);
            Ok(serde_json::to_value(report)?)
        }
        "restore-backup" => {
            let game_id = require_flag(args, "--game")?;
            validate_game_id(&game_id)?;
            let rec = if let Some(sp) = flag_val(args, "--save-path").filter(|s| !s.trim().is_empty()) {
                let name = flag_val(args, "--name")
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| game_id.clone());
                GameRecord {
                    game_id: game_id.clone(),
                    name,
                    steam_app_id: None,
                    shortcut_app_id: None,
                    alt_name: None,
                    cover_path: None,
                    install_dir: None,
                    proton_prefix: None,
                    source: SaveSourceKind::ManualOverride,
                    save_path: Some(sp),
                    manual_path: None,
                    candidate_paths: Vec::new(),
                    local: None,
                    remote: None,
                    backup: None,
                    planned_direction: SyncDirection::UpToDate,
                    is_favorite: false,
                    is_hidden: false,
                    has_custom_name: false,
                }
            } else {
                let manifest = SaveManifest::load_default();
                let steam = SteamEnvironment::discover();
                let remote = BTreeMap::new();
                let games = discover_games(&paths, &manifest, &steam, &remote)?;
                games
                    .into_iter()
                    .find(|g| g.game_id == game_id)
                    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Game not found"))?
            };
            let outcome = savesync_core::activity::track(&paths,&rec.game_id,&rec.name,false,true,||restore_game_backup(&paths,&rec))?;
            Ok(serde_json::to_value(outcome)?)
        }
        "delete-backup" => {
            let game_id = require_flag(args, "--game")?;
            delete_backup(&paths, &game_id)?;
            Ok(serde_json::to_value(OkPayload {
                ok: true,
                message: "Local backup removed".to_owned(),
            })?)
        }
        "cloud-storage" => {
            if !drive.connected() {
                return Err(io::Error::other("Connect OneDrive first"));
            }
            let info = drive.cloud_storage_info()?;
            Ok(serde_json::to_value(info)?)
        }
        "delete-cloud" => {
            if !drive.connected() {
                return Err(io::Error::other("Connect OneDrive first"));
            }
            let game_id = require_flag(args, "--game")?;
            drive.delete_cloud_game(&game_id)?;
            Ok(serde_json::to_value(OkPayload {
                ok: true,
                message: "Deleted cloud save".to_owned(),
            })?)
        }
        "set-path" => {
            let game_id = require_flag(args, "--game")?;
            let path = require_flag(args, "--path")?;
            let p = PathBuf::from(&path);
            if !p.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "Selected save path does not exist or is not a folder",
                ));
            }
            paths.set_manual_path(&game_id, &p)?;
            Ok(serde_json::to_value(OkPayload {
                ok: true,
                message: "Save path updated".to_owned(),
            })?)
        }
        "clear-path" => {
            let game_id = require_flag(args, "--game")?;
            paths.clear_manual_path(&game_id)?;
            Ok(serde_json::to_value(OkPayload {
                ok: true,
                message: "Manual override cleared".to_owned(),
            })?)
        }
        "add-custom" => {
            let name = require_flag(args, "--name")?;
            let path = flag_val(args, "--path")
                .map(|s| s.trim().to_owned())
                .unwrap_or_default();
            if !path.is_empty() && !PathBuf::from(&path).is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "Selected save path does not exist or is not a folder",
                ));
            }
            let manifest = SaveManifest::load_default();
            let matched_steam_id = manifest
                .lookup_with_steam_id(None, &name)
                .and_then(|(id, _)| id);

            let game_id = match flag_val(args, "--id") {
                Some(raw) if !raw.trim().is_empty() => {
                    let clean = raw.trim().to_owned();
                    validate_game_id(&clean)?;
                    clean
                }
                _ => {
                    if let Some(appid) = matched_steam_id {
                        format!("steam_{appid}")
                    } else {
                        let base = sanitize_custom_game_id(&name);
                        let cfg = paths.load_config()?;
                        if cfg.custom_games.iter().any(|c| c.game_id == base) {
                            format!("{}_{}", base, now_utc_ms() % 100_000)
                        } else {
                            base
                        }
                    }
                }
            };
            paths.add_or_update_custom_game(CustomGameEntry {
                game_id: game_id.clone(),
                name,
                save_path: path,
                steam_app_id: matched_steam_id,
            })?;
            Ok(serde_json::json!({ "ok": true, "game_id": game_id }))
        }
        "remove-custom" => {
            let game_id = require_flag(args, "--game")?;
            paths.remove_custom_game(&game_id)?;
            Ok(serde_json::to_value(OkPayload {
                ok: true,
                message: "Custom game removed".to_owned(),
            })?)
        }
        "list-roots" => {
            let roots = paths.game_roots()?;
            Ok(serde_json::to_value(roots)?)
        }
        "add-root" => {
            let path = require_flag(args, "--path")?;
            let cfg = paths.add_game_root(&PathBuf::from(&path))?;
            Ok(serde_json::json!({ "ok": true, "game_roots": cfg.game_roots }))
        }
        "remove-root" => {
            let path = require_flag(args, "--path")?;
            let cfg = paths.remove_game_root(&path)?;
            Ok(serde_json::json!({ "ok": true, "game_roots": cfg.game_roots }))
        }
        "fetch-covers" => {
            let force = args.iter().any(|a| a == "--force");
            let manifest = SaveManifest::load_default();
            let steam = SteamEnvironment::discover();
            let remote = BTreeMap::new();
            let games = discover_games(&paths, &manifest, &steam, &remote)?;
            let client = build_http_client()?;
            let mut out = BTreeMap::new();
            let mut remote_lookups = 0usize;
            for g in &games {
                if !force {
                    if let Some(ref cp) = g.cover_path {
                        out.insert(g.game_id.clone(), cp.clone());
                        continue;
                    }
                }
                if remote_lookups >= 30 {
                    continue;
                }
                remote_lookups += 1;
                if let Some(p) = ensure_cover_cached(&client, &paths, &steam, g, force) {
                    out.insert(g.game_id.clone(), p.to_string_lossy().to_string());
                }
            }
            Ok(serde_json::to_value(out)?)
        }
        "toggle-favorite" => {
            let game_id = require_flag(args, "--game")?;
            let is_favorite = paths.toggle_favorite(&game_id)?;
            Ok(serde_json::json!({ "ok": true, "is_favorite": is_favorite }))
        }
        "set-hidden" => {
            let game_id = require_flag(args, "--game")?;
            let hidden_raw = flag_val(args, "--hidden").unwrap_or_else(|| "true".to_owned());
            let hidden = matches!(hidden_raw.to_ascii_lowercase().as_str(), "1" | "true" | "yes");
            paths.set_hidden(&game_id, hidden)?;
            Ok(serde_json::json!({ "ok": true, "hidden": hidden }))
        }
        "grid-key" => {
            let key:String=serde_json::from_reader(io::stdin().lock())?;
            savesync_core::covers::save_grid_key(&paths,&key)?;
            Ok(serde_json::json!(true))
        }
        "cover-options" => {
            let query=require_flag(args,"--query")?;
            Ok(serde_json::to_value(savesync_core::covers::options(&paths,&query,None))?)
        }
        "choose-cover" => {
            let id=require_flag(args,"--game")?;
            let file=PathBuf::from(require_flag(args,"--path")?);
            let selected=savesync_core::covers::choose(&paths,&id,&file)?;
            Ok(serde_json::json!({"cover_path":selected}))
        }
        "refresh-cover" => {
            let game_id = require_flag(args, "--game")?;
            validate_game_id(&game_id)?;
            let manifest = SaveManifest::load_default();
            let steam = SteamEnvironment::discover();
            let games = discover_games(&paths, &manifest, &steam, &BTreeMap::new())?;
            let rec = games
                .into_iter()
                .find(|g| g.game_id == game_id)
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Game not found"))?;
            let client = build_http_client()?;
            let cover = refresh_single_cover(&client, &paths, &steam, &rec)
                .map(|p| p.to_string_lossy().to_string());
            Ok(serde_json::json!({ "ok": true, "cover_path": cover }))
        }
        "rename-game" => {
            let game_id = require_flag(args, "--game")?;
            let name = flag_val(args, "--name").unwrap_or_default();
            paths.set_custom_name(&game_id, &name)?;
            Ok(serde_json::json!({ "ok": true, "name": name.trim() }))
        }
        "set-backups-dir" => {
            let path = require_flag(args, "--path")?;
            paths.set_backups_dir(&PathBuf::from(&path))?;
            let reloaded = AppPaths::discover()?;
            Ok(serde_json::json!({
                "ok": true,
                "backups_dir": reloaded.backups_dir.to_string_lossy(),
                "custom_backups_dir": reloaded.custom_backups_dir().unwrap_or(None),
            }))
        }
        "clear-backups-dir" => {
            paths.clear_backups_dir()?;
            let reloaded = AppPaths::discover()?;
            Ok(serde_json::json!({
                "ok": true,
                "backups_dir": reloaded.backups_dir.to_string_lossy(),
                "custom_backups_dir": null,
            }))
        }
        "config-backup" => {
            if !drive.connected() {
                return Err(io::Error::other("Connect OneDrive first"));
            }
            let profile = drive.backup_config_to_cloud()?;
            Ok(serde_json::to_value(profile)?)
        }
        "config-list" => {
            if !drive.connected() {
                return Err(io::Error::other("Connect OneDrive first"));
            }
            let overview = drive.list_cloud_configs()?;
            Ok(serde_json::to_value(overview)?)
        }
        "config-restore" => {
            if !drive.connected() {
                return Err(io::Error::other("Connect OneDrive first"));
            }
            let profile_id = flag_val(args, "--profile").filter(|s| !s.trim().is_empty());
            let shared_only = args.iter().any(|a| a == "--shared-only");
            let outcome = drive.restore_config_from_cloud(profile_id.as_deref(), shared_only)?;
            Ok(serde_json::to_value(outcome)?)
        }
        other => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("Unknown subcommand: {other}"),
        )),
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(val) => {
            println!("{val}");
        }
        Err(err) => {
            let payload = ErrorPayload {
                error: err.to_string(),
            };
            eprintln!("{}", serde_json::to_string(&payload).unwrap_or_default());
            process::exit(1);
        }
    }
}
