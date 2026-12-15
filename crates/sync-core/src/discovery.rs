use crate::backup::get_backup_info;
use crate::config::AppPaths;
use crate::covers::resolve_local_cover;
use crate::manifest::SaveManifest;
use crate::model::{
    normalize_title_key, sanitize_folder_game_id, GameRecord, RemoteSaveManifest, SaveSourceKind,
    SyncDirection, SyncMode, UserConfig,
};
use crate::snapshot::scan_save_dir;
use crate::steam::{steam_userdata_remote, SteamEnvironment};
use crate::sync::decide_sync;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub(crate) struct VarContext {
    steam_root: Option<PathBuf>,
    install_dir: Option<PathBuf>,
    user_ids: Vec<String>,
    os_user: String,
    home: PathBuf,
    win_appdata: Option<PathBuf>,
    win_local_appdata: Option<PathBuf>,
    win_local_appdata_low: Option<PathBuf>,
    win_documents: Option<PathBuf>,
    win_saved_games: Option<PathBuf>,
    win_public: Option<PathBuf>,
    win_program_data: Option<PathBuf>,
    win_dir: Option<PathBuf>,
    xdg_data: PathBuf,
    xdg_config: PathBuf,
}

#[cfg(windows)]
fn documents_folder() -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, ptr};
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath},
    };
    static DOCUMENTS: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DOCUMENTS.get_or_init(|| {
        let mut raw = ptr::null_mut();
        // The shell owns the redirection settings and returns a CoTaskMem-allocated
        // NUL-terminated UTF-16 buffer. Copy it before releasing the allocation.
        unsafe {
            let hr = SHGetKnownFolderPath(&FOLDERID_Documents, 0, ptr::null_mut(), &mut raw);
            let result = if hr >= 0 && !raw.is_null() {
                let mut len = 0;
                while *raw.add(len) != 0 {
                    len += 1;
                }
                Some(PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, len))))
            } else {
                None
            };
            CoTaskMemFree(raw.cast());
            result.filter(|path| path.is_absolute())
        }
    }).clone()
}

#[cfg(not(windows))]
fn documents_folder() -> Option<PathBuf> {
    None
}

impl VarContext {
    fn for_windows(
        steam: &SteamEnvironment,
        install_dir: Option<&Path>,
    ) -> Self {
        let user_profile = env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Users\User"));
        let appdata = env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| user_profile.join("AppData").join("Roaming"));
        let local_appdata = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| user_profile.join("AppData").join("Local"));
        let os_user = env::var("USERNAME").unwrap_or_else(|_| "User".to_owned());

        Self {
            steam_root: steam.steam_roots.first().cloned(),
            install_dir: install_dir.map(Path::to_path_buf),
            user_ids: steam.user_ids.clone(),
            os_user,
            win_local_appdata_low: Some(user_profile.join("AppData").join("LocalLow")),
            win_documents: Some(documents_folder().unwrap_or_else(|| user_profile.join("Documents"))),
            win_saved_games: Some(user_profile.join("Saved Games")),
            win_public: Some(
                env::var_os("PUBLIC")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public")),
            ),
            win_program_data: Some(
                env::var_os("PROGRAMDATA")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData")),
            ),
            win_dir: Some(
                env::var_os("WINDIR")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(r"C:\Windows")),
            ),
            xdg_data: local_appdata.clone(),
            xdg_config: appdata.clone(),
            home: user_profile,
            win_appdata: Some(appdata),
            win_local_appdata: Some(local_appdata),
        }
    }

    fn for_linux(
        steam: &SteamEnvironment,
        install_dir: Option<&Path>,
        proton_prefix: Option<&Path>,
    ) -> Self {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/home/deck"));
        let xdg_data = env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        let xdg_config = env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));

        let drive_c = proton_prefix
            .map(|pfx| pfx.join("drive_c"))
            .or_else(|| {
                let wine_c = home.join(".wine/drive_c");
                wine_c.is_dir().then_some(wine_c)
            });

        let has_proton = proton_prefix.is_some();
        let os_user = if has_proton {
            "steamuser".to_owned()
        } else {
            env::var("USER").unwrap_or_else(|_| "deck".to_owned())
        };

        let pfx_user = drive_c.as_ref().map(|dc| dc.join("users").join(&os_user));
        let effective_home = if has_proton {
            pfx_user.clone().unwrap_or_else(|| home.clone())
        } else {
            home
        };

        Self {
            steam_root: steam.steam_roots.first().cloned(),
            install_dir: install_dir.map(Path::to_path_buf),
            user_ids: steam.user_ids.clone(),
            os_user,
            home: effective_home,
            win_appdata: pfx_user.as_ref().map(|u| u.join("AppData/Roaming")),
            win_local_appdata: pfx_user.as_ref().map(|u| u.join("AppData/Local")),
            win_local_appdata_low: pfx_user.as_ref().map(|u| u.join("AppData/LocalLow")),
            win_documents: pfx_user.as_ref().map(|u| u.join("Documents")),
            win_saved_games: pfx_user.as_ref().map(|u| u.join("Saved Games")),
            win_public: drive_c.as_ref().map(|dc| dc.join("users/Public")),
            win_program_data: drive_c.as_ref().map(|dc| dc.join("ProgramData")),
            win_dir: drive_c.as_ref().map(|dc| dc.join("windows")),
            xdg_data,
            xdg_config,
        }
    }
}

pub(crate) fn expand_template_paths(template: &str, ctx: &VarContext) -> Vec<PathBuf> {
    let mut variants = vec![template.replace('\\', "/")];

    if template.contains("<storeUserId>") {
        let mut next = Vec::new();
        for v in variants {
            if ctx.user_ids.is_empty() {
                next.push(v.replace("<storeUserId>", "*"));
            } else {
                for uid in &ctx.user_ids {
                    next.push(v.replace("<storeUserId>", uid));
                }
                next.push(v.replace("<storeUserId>", "*"));
            }
        }
        variants = next;
    }

    let opt_str = |p: &Option<PathBuf>| p.as_ref().map(|v| v.to_string_lossy().to_string());
    let replacements: [(&str, Option<String>); 15] = [
        ("<base>", opt_str(&ctx.install_dir)),
        ("<game>", opt_str(&ctx.install_dir)),
        ("<root>", opt_str(&ctx.steam_root)),
        ("<home>", Some(ctx.home.to_string_lossy().to_string())),
        ("<osUserName>", Some(ctx.os_user.clone())),
        ("<winAppData>", opt_str(&ctx.win_appdata)),
        ("<winLocalAppData>", opt_str(&ctx.win_local_appdata)),
        ("<winLocalAppDataLow>", opt_str(&ctx.win_local_appdata_low)),
        ("<winDocuments>", opt_str(&ctx.win_documents)),
        ("<winSavedGames>", opt_str(&ctx.win_saved_games)),
        ("<winPublic>", opt_str(&ctx.win_public)),
        ("<winProgramData>", opt_str(&ctx.win_program_data)),
        ("<winDir>", opt_str(&ctx.win_dir)),
        ("<xdgData>", Some(ctx.xdg_data.to_string_lossy().to_string())),
        ("<xdgConfig>", Some(ctx.xdg_config.to_string_lossy().to_string())),
    ];

    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for mut s in variants {
        let mut unresolved = false;
        for (ph, val) in &replacements {
            if s.contains(ph) {
                if let Some(v) = val {
                    s = s.replace(ph, &v.replace('\\', "/"));
                } else {
                    unresolved = true;
                    break;
                }
            }
        }
        if unresolved || (s.contains('<') && s.contains('>')) {
            continue;
        }
        let cleaned = strip_trailing_file_glob(&s);
        for expanded in expand_wildcards(&cleaned) {
            if seen.insert(expanded.clone()) {
                out.push(expanded);
            }
        }
    }
    out
}

fn strip_trailing_file_glob(path_str: &str) -> String {
    let trimmed = path_str.trim_end_matches('/');
    if let Some((parent, last)) = trimmed.rsplit_once('/') {
        if last.contains('*') || last.contains('?') {
            return parent.to_owned();
        }
    }
    trimmed.to_owned()
}

fn expand_wildcards(path_str: &str) -> Vec<PathBuf> {
    if !path_str.contains('*') {
        return vec![PathBuf::from(path_str)];
    }
    // Path components preserve the root of C:/... and UNC shares during expansion.
    let mut current = vec![PathBuf::new()];
    for component in Path::new(path_str).components() {
        let part = component.as_os_str();
        let mut next = Vec::new();
        for base in &current {
            if part.to_string_lossy().contains('*') {
                if let Ok(entries) = fs::read_dir(base) {
                    for e in entries.flatten() {
                        if e.path().is_dir() {
                            next.push(e.path());
                        }
                    }
                }
            } else {
                next.push(base.join(part));
            }
        }
        current = next;
        if current.is_empty() {
            break;
        }
    }
    current
}

fn pick_best_save_dir(candidates: &[PathBuf], require_existing_dir: bool) -> Option<PathBuf> {
    for c in candidates {
        if let Ok(Some(_)) = scan_save_dir(c) {
            return Some(c.clone());
        }
    }
    for c in candidates {
        if c.is_dir() {
            return Some(c.clone());
        }
    }
    if require_existing_dir {
        None
    } else {
        candidates.first().cloned()
    }
}

fn fuzzy_dir_match(dir_norm: &str, needle: &str) -> bool {
    if dir_norm.len() < 3 || needle.len() < 3 {
        return false;
    }
    if dir_norm == needle {
        return true;
    }
    if needle.len() >= 5 && dir_norm.contains(needle) {
        return true;
    }
    dir_norm.len() >= 6
        && needle.contains(dir_norm)
        && dir_norm.len().saturating_mul(2) >= needle.len()
}

fn is_skipped_install_subdir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with('.')
        || lower.starts_with('$')
        || matches!(
            lower.as_str(),
            "engine"
                | "_commonredist"
                | "redist"
                | "directx"
                | "system volume information"
                | "__pycache__"
                | "tmp"
                | "temp"
                | "cache"
                | "logs"
                | "backups"
        )
}

fn in_folder_save_candidates(install_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(install_dir) else {
        return out;
    };

    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "save"
                | "saves"
                | "savedata"
                | "savegames"
                | "save_data"
                | "save_games"
                | "userdata"
                | "profiles"
                | "remote"
        ) {
            out.push(path);
        } else if lower == "steam_settings" {
            let emu_saves = path.join("saves");
            if emu_saves.is_dir() {
                out.push(emu_saves);
            }
        } else if !is_skipped_install_subdir(&name) {
            subdirs.push(path);
        }
    }

    for sub in subdirs {
        for tail in ["Saved/SaveGames", "Saved/Saves", "saved/savegames", "saved/saves"] {
            let cand = sub.join(tail);
            if cand.is_dir() {
                out.push(cand);
            }
        }
    }
    out
}

fn heuristic_candidates(
    steam: &SteamEnvironment,
    app_id: Option<u32>,
    names: &[&str],
    install_dir: Option<&Path>,
    proton_prefix: Option<&Path>,
) -> Vec<PathBuf> {
    // Visions of Mana stores progress only in its per-account SaveGames folder.
    // Its AppData and My Games parents also contain unrelated engine files.
    if app_id == Some(2490990) {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(id) = app_id {
        out.extend(steam_userdata_remote(steam, id));
    }
    if let Some(dir) = install_dir {
        out.extend(in_folder_save_candidates(dir));
    }

    let needles: Vec<String> = names
        .iter()
        .map(|n| normalize_title_key(n))
        .filter(|n| n.len() >= 3)
        .collect();

    let (search_roots, goldberg_base) = if cfg!(windows) {
        let ctx = VarContext::for_windows(steam, install_dir);
        let gb = ctx.win_appdata.clone();
        let roots: Vec<PathBuf> = [
            ctx.win_appdata,
            ctx.win_local_appdata,
            ctx.win_local_appdata_low,
            ctx.win_documents.clone(),
            ctx.win_documents.map(|d| d.join("My Games")),
            ctx.win_saved_games,
        ]
        .into_iter()
        .flatten()
        .collect();
        (roots, gb)
    } else {
        let ctx = VarContext::for_linux(steam, install_dir, proton_prefix);
        let gb = ctx.win_appdata.clone();
        let mut roots: Vec<PathBuf> = [
            ctx.win_appdata,
            ctx.win_local_appdata,
            ctx.win_local_appdata_low,
            ctx.win_documents.clone(),
            ctx.win_documents.map(|d| d.join("My Games")),
            ctx.win_saved_games,
        ]
        .into_iter()
        .flatten()
        .collect();
        if proton_prefix.is_none() {
            roots.push(ctx.xdg_data);
            roots.push(ctx.xdg_config);
        }
        (roots, gb)
    };

    if let (Some(id), Some(appdata)) = (app_id, goldberg_base) {
        for emu in ["Goldberg SteamEmu Saves", "GSE Saves"] {
            let p = appdata.join(emu).join(id.to_string());
            if p.is_dir() {
                out.push(p);
            }
        }
    }

    if needles.is_empty() {
        return out;
    }

    for root in search_roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for e in entries.flatten() {
            if !e.path().is_dir() {
                continue;
            }
            let dir_name = e.file_name().to_string_lossy().to_string();
            let norm = normalize_title_key(&dir_name);
            if needles.iter().any(|needle| fuzzy_dir_match(&norm, needle)) {
                out.push(e.path());
            } else if let Ok(sub) = fs::read_dir(e.path()) {
                for se in sub.flatten() {
                    if !se.path().is_dir() {
                        continue;
                    }
                    let sn = normalize_title_key(&se.file_name().to_string_lossy());
                    if needles.iter().any(|needle| fuzzy_dir_match(&sn, needle)) {
                        out.push(se.path());
                    }
                }
            }
        }
    }
    out
}

fn expand_manifest_for_target(
    entry: &crate::manifest::ManifestEntry,
    steam: &SteamEnvironment,
    install_dir: Option<&Path>,
    proton_prefix: Option<&Path>,
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let mut seen = BTreeSet::new();
    if cfg!(windows) {
        let ctx = VarContext::for_windows(steam, install_dir);
        for tmpl in &entry.win {
            for p in expand_template_paths(tmpl, &ctx) {
                if seen.insert(p.clone()) {
                    candidates.push(p);
                }
            }
        }
    } else {
        let ctx = VarContext::for_linux(steam, install_dir, proton_prefix);
        let prefer_win = proton_prefix.is_some() || entry.linux.is_empty();
        let tmpls = if prefer_win { &entry.win } else { &entry.linux };
        for tmpl in tmpls {
            for p in expand_template_paths(tmpl, &ctx) {
                if seen.insert(p.clone()) {
                    candidates.push(p);
                }
            }
        }
        if prefer_win {
            for tmpl in &entry.linux {
                for p in expand_template_paths(tmpl, &ctx) {
                    if seen.insert(p.clone()) {
                        candidates.push(p);
                    }
                }
            }
        }
    }
    candidates
}

fn resolve_display_name(
    cfg: &UserConfig,
    game_id: &str,
    default_name: String,
    default_alt: Option<String>,
) -> (String, Option<String>, bool) {
    if let Some(custom) = cfg.custom_names.get(game_id) {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return (trimmed.to_owned(), None, true);
        }
    }
    (default_name, default_alt, false)
}

pub fn discover_games(
    paths: &AppPaths,
    manifest: &SaveManifest,
    steam: &SteamEnvironment,
    remote_games: &BTreeMap<String, RemoteSaveManifest>,
) -> std::io::Result<Vec<GameRecord>> {
    let cfg: UserConfig = paths.load_config()?;
    let favorites: BTreeSet<String> = cfg.favorites.iter().cloned().collect();
    let hidden: BTreeSet<String> = cfg.hidden_games.iter().cloned().collect();
    let mut records_by_id: BTreeMap<String, GameRecord> = BTreeMap::new();

    for game in &steam.games {
        let game_id = format!("steam_{}", game.app_id);
        let manual_path = cfg.manual_paths.get(&game_id).cloned();

        let mut candidates = Vec::new();
        let mut seen = BTreeSet::new();
        if let Some((_, entry)) = manifest.lookup_with_steam_id(Some(game.app_id), &game.name) {
            for p in expand_manifest_for_target(
                entry,
                steam,
                Some(&game.install_dir),
                game.proton_prefix.as_deref(),
            ) {
                if seen.insert(p.clone()) {
                    candidates.push(p);
                }
            }
        }

        let used_manifest = !candidates.is_empty();
        let names = [game.name.as_str()];
        for p in heuristic_candidates(
            steam,
            Some(game.app_id),
            &names,
            Some(&game.install_dir),
            game.proton_prefix.as_deref(),
        ) {
            if seen.insert(p.clone()) {
                candidates.push(p);
            }
        }

        let effective_path: Option<PathBuf> = if let Some(mp) = &manual_path {
            Some(PathBuf::from(mp))
        } else {
            pick_best_save_dir(&candidates, false)
        };

        let source = if manual_path.is_some() {
            SaveSourceKind::ManualOverride
        } else if used_manifest {
            SaveSourceKind::SteamAuto
        } else {
            SaveSourceKind::SteamHeuristic
        };

        let local = effective_path
            .as_deref()
            .and_then(|p| scan_save_dir(p).ok().flatten());
        let remote = remote_games.get(&game_id).cloned();
        let backup = get_backup_info(paths, &game_id)?;
        let planned_direction = decide_sync(local.as_ref(), remote.as_ref(), SyncMode::Auto);

        let cover_path = resolve_local_cover(paths, steam, &game_id, Some(game.app_id), None)
            .map(|p| p.to_string_lossy().to_string());
        let (name, alt_name, has_custom_name) =
            resolve_display_name(&cfg, &game_id, game.name.clone(), None);

        records_by_id.insert(
            game_id.clone(),
            GameRecord {
                is_favorite: favorites.contains(&game_id),
                is_hidden: hidden.contains(&game_id),
                has_custom_name,
                game_id,
                name,
                steam_app_id: Some(game.app_id),
                shortcut_app_id: None,
                alt_name,
                cover_path,
                install_dir: Some(game.install_dir.to_string_lossy().to_string()),
                source,
                save_path: effective_path.map(|p| p.to_string_lossy().to_string()),
                manual_path,
                candidate_paths: candidates
                    .into_iter()
                    .map(|p| p.to_string_lossy().to_string())
                    .collect(),
                local,
                remote,
                backup,
                planned_direction,
            },
        );
    }

    for root_str in &cfg.game_roots {
        let root_path = Path::new(root_str);
        let Ok(entries) = fs::read_dir(root_path) else {
            continue;
        };
        let mut dirs: Vec<_> = entries.flatten().filter(|e| e.path().is_dir()).collect();
        dirs.sort_by_key(|e| e.file_name());

        for entry in dirs {
            let folder_name = entry.file_name().to_string_lossy().to_string();
            if is_skipped_install_subdir(&folder_name) {
                continue;
            }
            let install_dir = entry.path();
            let shortcut = steam.find_shortcut_for_dir(&install_dir);
            let proton_prefix = shortcut.and_then(|s| s.proton_prefix.as_deref());

            let manifest_hit = manifest
                .lookup_with_steam_id(None, &folder_name)
                .or_else(|| {
                    shortcut.and_then(|sc| manifest.lookup_with_steam_id(None, &sc.name))
                });

            let (game_id, steam_app_id, manifest_entry) = match manifest_hit {
                Some((Some(appid), ment)) => (format!("steam_{appid}"), Some(appid), Some(ment)),
                Some((None, ment)) => (sanitize_folder_game_id(&folder_name), None, Some(ment)),
                None => (sanitize_folder_game_id(&folder_name), None, None),
            };

            if records_by_id.contains_key(&game_id) {
                continue;
            }

            let manual_path = cfg.manual_paths.get(&game_id).cloned();
            let mut candidates = Vec::new();
            let mut seen = BTreeSet::new();
            if let Some(ment) = manifest_entry {
                for p in expand_manifest_for_target(ment, steam, Some(&install_dir), proton_prefix) {
                    if seen.insert(p.clone()) {
                        candidates.push(p);
                    }
                }
            }
            let used_manifest = !candidates.is_empty();

            let mut names: Vec<&str> = vec![folder_name.as_str()];
            if let Some(sc) = shortcut {
                if sc.name != folder_name {
                    names.push(sc.name.as_str());
                }
            }
            for p in heuristic_candidates(
                steam,
                steam_app_id,
                &names,
                Some(&install_dir),
                proton_prefix,
            ) {
                if seen.insert(p.clone()) {
                    candidates.push(p);
                }
            }

            let effective_path = if let Some(mp) = &manual_path {
                Some(PathBuf::from(mp))
            } else {
                pick_best_save_dir(&candidates, true)
            };

            let source = if manual_path.is_some() {
                SaveSourceKind::ManualOverride
            } else if used_manifest {
                SaveSourceKind::FolderAuto
            } else {
                SaveSourceKind::FolderHeuristic
            };

            let local = effective_path
                .as_deref()
                .and_then(|p| scan_save_dir(p).ok().flatten());
            let remote = remote_games.get(&game_id).cloned();
            let backup = get_backup_info(paths, &game_id)?;
            let planned_direction = decide_sync(local.as_ref(), remote.as_ref(), SyncMode::Auto);

            let shortcut_app_id = shortcut.map(|s| s.app_id);
            let default_alt = shortcut
                .filter(|s| s.name != folder_name)
                .map(|s| s.name.clone());
            let cover_path = resolve_local_cover(paths, steam, &game_id, steam_app_id, shortcut_app_id)
                .map(|p| p.to_string_lossy().to_string());
            let (name, alt_name, has_custom_name) =
                resolve_display_name(&cfg, &game_id, folder_name, default_alt);

            records_by_id.insert(
                game_id.clone(),
                GameRecord {
                    is_favorite: favorites.contains(&game_id),
                    is_hidden: hidden.contains(&game_id),
                    has_custom_name,
                    game_id,
                    name,
                    steam_app_id,
                    shortcut_app_id,
                    alt_name,
                    cover_path,
                    install_dir: Some(install_dir.to_string_lossy().to_string()),
                    source,
                    save_path: effective_path.map(|p| p.to_string_lossy().to_string()),
                    manual_path,
                    candidate_paths: candidates
                        .into_iter()
                        .map(|p| p.to_string_lossy().to_string())
                        .collect(),
                    local,
                    remote,
                    backup,
                    planned_direction,
                },
            );
        }
    }

    for custom in &cfg.custom_games {
        let manual_override = cfg.manual_paths.get(&custom.game_id).cloned();
        let explicit_path = if !custom.save_path.trim().is_empty() {
            Some(custom.save_path.trim().to_owned())
        } else {
            manual_override
        };

        let manifest_hit = manifest.lookup_with_steam_id(custom.steam_app_id, &custom.name);
        let steam_app_id = custom
            .steam_app_id
            .or_else(|| manifest_hit.and_then(|(id, _)| id))
            .or_else(|| {
                custom
                    .game_id
                    .strip_prefix("steam_")
                    .and_then(|s| s.parse::<u32>().ok())
            });

        let mut candidates = Vec::new();
        let mut seen = BTreeSet::new();
        if let Some((_, ment)) = manifest_hit {
            for p in expand_manifest_for_target(ment, steam, None, None) {
                if seen.insert(p.clone()) {
                    candidates.push(p);
                }
            }
        }
        let custom_names = [custom.name.as_str()];
        for p in heuristic_candidates(steam, steam_app_id, &custom_names, None, None) {
            if seen.insert(p.clone()) {
                candidates.push(p);
            }
        }

        let effective_path = if let Some(ref ep) = explicit_path {
            Some(PathBuf::from(ep))
        } else {
            pick_best_save_dir(&candidates, true)
        };
        let local = effective_path
            .as_deref()
            .and_then(|p| scan_save_dir(p).ok().flatten());
        let remote = remote_games.get(&custom.game_id).cloned();
        let backup = get_backup_info(paths, &custom.game_id)?;
        let planned_direction = decide_sync(local.as_ref(), remote.as_ref(), SyncMode::Auto);
        let cover_path = resolve_local_cover(paths, steam, &custom.game_id, steam_app_id, None)
            .map(|p| p.to_string_lossy().to_string());

        let mut candidate_strings: Vec<String> = candidates
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        if let Some(ref ep) = explicit_path {
            if !candidate_strings.contains(ep) {
                candidate_strings.insert(0, ep.clone());
            }
        }

        let (name, alt_name, has_custom_name) =
            resolve_display_name(&cfg, &custom.game_id, custom.name.clone(), None);
        records_by_id.insert(
            custom.game_id.clone(),
            GameRecord {
                is_favorite: favorites.contains(&custom.game_id),
                is_hidden: hidden.contains(&custom.game_id),
                has_custom_name,
                game_id: custom.game_id.clone(),
                name,
                steam_app_id,
                shortcut_app_id: None,
                alt_name,
                cover_path,
                install_dir: None,
                source: SaveSourceKind::CustomGame,
                save_path: effective_path.map(|p| p.to_string_lossy().to_string()),
                manual_path: explicit_path,
                candidate_paths: candidate_strings,
                local,
                remote,
                backup,
                planned_direction,
            },
        );
    }

    for (gid, remote) in remote_games {
        if records_by_id.contains_key(gid) {
            continue;
        }
        let manual_path = cfg.manual_paths.get(gid).cloned();
        let local = manual_path
            .as_deref()
            .and_then(|p| scan_save_dir(Path::new(p)).ok().flatten());
        let backup = get_backup_info(paths, gid)?;
        let planned_direction = decide_sync(local.as_ref(), Some(remote), SyncMode::Auto);
        let steam_app_id = gid.strip_prefix("steam_").and_then(|s| s.parse::<u32>().ok());
        let cover_path = resolve_local_cover(paths, steam, gid, steam_app_id, None)
            .map(|p| p.to_string_lossy().to_string());
        let (name, alt_name, has_custom_name) =
            resolve_display_name(&cfg, gid, remote.game_name.clone(), None);
        records_by_id.insert(
            gid.clone(),
            GameRecord {
                is_favorite: favorites.contains(gid),
                is_hidden: hidden.contains(gid),
                has_custom_name,
                game_id: gid.clone(),
                name,
                steam_app_id,
                shortcut_app_id: None,
                alt_name,
                cover_path,
                install_dir: None,
                source: if manual_path.is_some() {
                    SaveSourceKind::ManualOverride
                } else {
                    SaveSourceKind::CloudOnly
                },
                save_path: manual_path.clone(),
                manual_path,
                candidate_paths: Vec::new(),
                local,
                remote: Some(remote.clone()),
                backup,
                planned_direction,
            },
        );
    }

    let dir_rank = |d: SyncDirection| -> u8 {
        match d {
            SyncDirection::Upload | SyncDirection::Download => 0,
            SyncDirection::UpToDate => 1,
            SyncDirection::NoSaveFound => 2,
        }
    };
    let mut list: Vec<GameRecord> = records_by_id.into_values().collect();
    list.sort_by(|a, b| {
        a.is_hidden
            .cmp(&b.is_hidden)
            .then_with(|| b.is_favorite.cmp(&a.is_favorite))
            .then_with(|| dir_rank(a.planned_direction).cmp(&dir_rank(b.planned_direction)))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_wildcard_preserves_absolute_documents_path() {
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        let root = env::temp_dir().join(format!("ss-documents-{}", u64::from_le_bytes(nonce)));
        let steam = root.join("OneDrive/Documentos/My Games/VisionsofMana/Steam");
        let expected = steam.join("12345/Saved/SaveGames");
        fs::create_dir_all(&expected).unwrap();
        let pattern = format!("{}/*/Saved/SaveGames", steam.to_string_lossy().replace('\\', "/"));
        assert_eq!(expand_wildcards(&pattern), vec![expected]);
        fs::remove_dir_all(root).unwrap();
    }
}
