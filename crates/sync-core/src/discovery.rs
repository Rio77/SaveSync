use crate::backup::get_backup_info;
use crate::config::AppPaths;
use crate::covers::resolve_local_cover;
use crate::manifest::SaveManifest;
use crate::model::{
    normalize_title_key, sanitize_folder_game_id, GameRecord, RemoteSaveManifest, SaveSourceKind,
    SyncDirection, UserConfig,
};
use crate::steam::{steam_userdata_remote, SteamEnvironment};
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
    win_documents: Vec<PathBuf>,
    win_saved_games: Option<PathBuf>,
    win_public: Option<PathBuf>,
    win_program_data: Option<PathBuf>,
    win_dir: Option<PathBuf>,
    xdg_data: PathBuf,
    xdg_config: PathBuf,
}

#[cfg(windows)]
pub(crate) fn documents_folder() -> Option<PathBuf> {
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
pub(crate) fn documents_folder() -> Option<PathBuf> {
    None
}

fn document_roots(
    registered: Option<PathBuf>,
    profile: &Path,
    onedrive: impl IntoIterator<Item = PathBuf>,
) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut add = |p: PathBuf| {
        if p.is_absolute() && !roots.contains(&p) {
            roots.push(p);
        }
    };
    add(registered.unwrap_or_else(|| profile.join("Documents")));
    for base in onedrive.into_iter().chain([profile.join("OneDrive")]) {
        for name in ["Documentos", "Documents"] {
            let dir = base.join(name);
            if dir.join("My Games").is_dir() {
                add(dir);
            }
        }
    }
    let local = profile.join("Documents");
    if local.join("My Games").is_dir() {
        add(local);
    }
    roots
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
            win_documents: document_roots(
                documents_folder(),
                &user_profile,
                ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
                    .into_iter().filter_map(env::var_os).map(PathBuf::from),
            ),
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
            win_documents: pfx_user.iter().map(|u| u.join("Documents")).collect(),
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
    let template = template.replace('\\', "/");
    let mut variants = if template.contains("<winDocuments>") {
        ctx.win_documents.iter().map(|dir| {
            template.replace("<winDocuments>", &dir.to_string_lossy().replace('\\', "/"))
        }).collect::<Vec<_>>()
    } else {
        vec![template]
    };

    if variants.iter().any(|v| v.contains("<storeUserId>")) {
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
    let replacements: [(&str, Option<String>); 14] = [
        ("<base>", opt_str(&ctx.install_dir)),
        ("<game>", opt_str(&ctx.install_dir)),
        ("<root>", opt_str(&ctx.steam_root)),
        ("<home>", Some(ctx.home.to_string_lossy().to_string())),
        ("<osUserName>", Some(ctx.os_user.clone())),
        ("<winAppData>", opt_str(&ctx.win_appdata)),
        ("<winLocalAppData>", opt_str(&ctx.win_local_appdata)),
        ("<winLocalAppDataLow>", opt_str(&ctx.win_local_appdata_low)),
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

fn dedicated_dir(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    matches!(name.as_str(), "save" | "saves" | "savedata" | "savegames" | "save_data" | "save_games")
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Evidence {
    None,
    Data,
    Save,
}

// Inspect names only, without hashing every candidate or following directory links.
// Stop at a dedicated save directory so its account-specific layout stays intact.
fn inspect_folder(
    dir: &Path,
    depth: usize,
    budget: &mut usize,
    mut nested: Option<&mut Vec<PathBuf>>,
) -> Evidence {
    if depth > 8 || *budget == 0 || !fs::symlink_metadata(dir)
        .is_ok_and(|m| m.is_dir() && !crate::config::is_link(&m)) {
        return Evidence::None;
    }
    if dedicated_dir(dir) {
        nested = None;
    }
    let Ok(entries) = fs::read_dir(dir) else { return Evidence::None };
    let mut result = Evidence::None;
    for entry in entries.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if kind.is_dir() {
            if matches!(name.as_str(), "config" | "configuration" | "logs" | "cache" | "crashes"
                | "collectedpsos" | "crashreportclient" | "shadercache" | "settings") {
                continue;
            }
            if let Some(paths) = nested.as_deref_mut() {
                if dedicated_dir(&path) {
                    paths.push(path);
                    continue;
                }
            }
            result = result.max(inspect_folder(&path, depth + 1, budget, nested.as_deref_mut()));
        } else if kind.is_file() {
            let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
            let evidence = match ext {
                "sav" | "save" | "savegame" | "srm" | "sl2" | "ess" | "fos" | "rpgsave" => Evidence::Save,
                "ini" | "cfg" | "log" | "dmp" | "upipelinecache" | "tmp" | "vdf" | "cache" => Evidence::None,
                _ if name.starts_with('.') || name.starts_with("config.") || name.starts_with("settings.")
                    || name.starts_with("gamesettings.") || name == "thumbs.db" => Evidence::None,
                _ => Evidence::Data,
            };
            result = result.max(evidence);
        }
    }
    result
}

fn push_game_folder(out: &mut Vec<PathBuf>, path: PathBuf) {
    let mut nested = Vec::new();
    let evidence = inspect_folder(&path, 0, &mut 4096, Some(&mut nested));
    // Keep sibling game data (for example character edits next to a save folder).
    // A parent containing only engine settings is never a sync destination.
    if evidence != Evidence::None {
        out.push(path);
    } else {
        nested.sort();
        out.extend(nested);
    }
}

fn pick_best_save_dir(candidates: &[PathBuf]) -> Option<PathBuf> {
    let mut fallback = None;
    let mut empty = None;
    for dir in candidates {
        let evidence = inspect_folder(dir, 0, &mut 4096, None);
        match evidence {
            Evidence::Save => return Some(dir.clone()),
            Evidence::Data if dedicated_dir(dir) => return Some(dir.clone()),
            Evidence::Data if fallback.is_none() => fallback = Some(dir.clone()),
            Evidence::None if empty.is_none() && dedicated_dir(dir)
                && fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && !crate::config::is_link(&m))
                && fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_none()) => {
                    empty = Some(dir.clone());
                }
            _ => {}
        }
    }
    fallback.or(empty)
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

    let ctx = if cfg!(windows) {
        VarContext::for_windows(steam, install_dir)
    } else {
        VarContext::for_linux(steam, install_dir, proton_prefix)
    };
    let goldberg_base = ctx.win_appdata.clone();
    let mut search_roots: Vec<PathBuf> = ctx.win_documents.iter()
        .map(|dir| dir.join("My Games")).collect();
    search_roots.extend(ctx.win_documents);
    search_roots.extend([ctx.win_saved_games, ctx.win_appdata, ctx.win_local_appdata,
        ctx.win_local_appdata_low].into_iter().flatten());
    if !cfg!(windows) && proton_prefix.is_none() {
        search_roots.extend([ctx.xdg_data, ctx.xdg_config]);
    }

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
                push_game_folder(&mut out, e.path());
            } else if dir_name.eq_ignore_ascii_case("My Games") {
                // Already searched as a separate root.
                continue;
            } else if let Ok(sub) = fs::read_dir(e.path()) {
                for se in sub.flatten() {
                    if !se.path().is_dir() {
                        continue;
                    }
                    let sn = normalize_title_key(&se.file_name().to_string_lossy());
                    if needles.iter().any(|needle| fuzzy_dir_match(&sn, needle)) {
                        push_game_folder(&mut out, se.path());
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

pub fn scan_games(
    paths: &AppPaths,
    manifest: &SaveManifest,
    steam: &SteamEnvironment,
    drive: &crate::onedrive::OneDriveClient,
) -> std::io::Result<Vec<GameRecord>> {
    let remote = drive.connected().then(|| drive.list_remote_manifests().ok()).flatten();
    let offline = remote.is_none();
    let mut games = discover_games(paths, manifest, steam, &remote.unwrap_or_default())?;
    if offline {
        for game in &mut games {
            if game.save_path.is_some() { game.planned_direction = SyncDirection::Unverified; }
        }
    }
    Ok(games)
}

pub fn discover_games(
    paths: &AppPaths,
    manifest: &SaveManifest,
    steam: &SteamEnvironment,
    remote_games: &BTreeMap<String, RemoteSaveManifest>,
) -> std::io::Result<Vec<GameRecord>> {
    discover_scoped(paths,manifest,steam,remote_games,None)
}

pub fn background_games(paths:&AppPaths, manifest:&SaveManifest, steam:&SteamEnvironment,
 drive:&crate::onedrive::OneDriveClient, compare:bool)->std::io::Result<Vec<GameRecord>>{
    let prefs=crate::automatic::Preferences::load(paths)?;
    if !prefs.enabled || !drive.connected(){return Ok(Vec::new())}
    let remote=compare.then(||drive.list_remote_manifests().ok()).flatten();
    let verified=remote.is_some();
    discover_scoped(paths,manifest,steam,&remote.unwrap_or_default(),Some((&prefs,verified)))
}

fn discover_scoped(
    paths: &AppPaths,
    manifest: &SaveManifest,
    steam: &SteamEnvironment,
    remote_games: &BTreeMap<String, RemoteSaveManifest>,
    filter: Option<(&crate::automatic::Preferences,bool)>,
) -> std::io::Result<Vec<GameRecord>> {
    let cfg: UserConfig = paths.load_config()?;
    let favorites: BTreeSet<String> = cfg.favorites.iter().cloned().collect();
    let hidden: BTreeSet<String> = cfg.hidden_games.iter().cloned().collect();
    let inspect = |paths:&AppPaths,id:&str,dir:Option<&Path>,remote:Option<&RemoteSaveManifest>| {
        if let Some((prefs,compare))=filter{
            if !compare||!prefs.accepts(id,favorites.contains(id),hidden.contains(id)){
                return (None,SyncDirection::Unverified)
            }
        }
        crate::sync::inspect(paths,id,dir,remote)
    };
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
            pick_best_save_dir(&candidates)
        };

        let source = if manual_path.is_some() {
            SaveSourceKind::ManualOverride
        } else if used_manifest {
            SaveSourceKind::SteamAuto
        } else {
            SaveSourceKind::SteamHeuristic
        };

        let remote = remote_games.get(&game_id).cloned();
        let backup = get_backup_info(paths, &game_id)?;
        let (local, planned_direction) = inspect(paths, &game_id, effective_path.as_deref(), remote.as_ref());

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
                proton_prefix: game.proton_prefix.as_ref().map(|p| p.to_string_lossy().into_owned()),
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

            let fallback_prefix = if shortcut.is_none() {
                steam_app_id.and_then(|id| steam.prefix_for_id(id))
            } else {
                None
            };
            let proton_prefix = shortcut.and_then(|s| s.proton_prefix.as_deref())
                .or(fallback_prefix.as_deref());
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
                pick_best_save_dir(&candidates)
            };

            let source = if manual_path.is_some() {
                SaveSourceKind::ManualOverride
            } else if used_manifest {
                SaveSourceKind::FolderAuto
            } else {
                SaveSourceKind::FolderHeuristic
            };

            let remote = remote_games.get(&game_id).cloned();
            let backup = get_backup_info(paths, &game_id)?;
            let (local, planned_direction) = inspect(paths, &game_id, effective_path.as_deref(), remote.as_ref());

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
                    proton_prefix: proton_prefix.map(|p| p.to_string_lossy().into_owned()),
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
        let prefix = records_by_id.get(&custom.game_id)
            .and_then(|g| g.proton_prefix.as_ref()).map(PathBuf::from)
            .or_else(|| steam_app_id.and_then(|id| steam.prefix_for_id(id)));
        if let Some((_, ment)) = manifest_hit {
            for p in expand_manifest_for_target(ment, steam, None, prefix.as_deref()) {
                if seen.insert(p.clone()) {
                    candidates.push(p);
                }
            }
        }
        let custom_names = [custom.name.as_str()];
        for p in heuristic_candidates(steam, steam_app_id, &custom_names, None, prefix.as_deref()) {
            if seen.insert(p.clone()) {
                candidates.push(p);
            }
        }

        let effective_path = if let Some(ref ep) = explicit_path {
            Some(PathBuf::from(ep))
        } else {
            pick_best_save_dir(&candidates)
        };
        let remote = remote_games.get(&custom.game_id).cloned();
        let backup = get_backup_info(paths, &custom.game_id)?;
        let (local, planned_direction) = inspect(paths, &custom.game_id, effective_path.as_deref(), remote.as_ref());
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
                proton_prefix: prefix.map(|p| p.to_string_lossy().into_owned()),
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

    for title in crate::eden::discover(paths) {
        let id = &title.id;
        let remote = remote_games.get(id).cloned();
        let manual = cfg.manual_paths.get(id).cloned();
        if records_by_id.contains_key(id) || (title.candidates.is_empty() && remote.is_none() && manual.is_none()) {
            continue;
        }
        let destination = manual.as_ref().map(PathBuf::from).or(title.destination)
            .filter(|p| paths.validate_save_path(p).is_ok());
        let (local, planned_direction) = inspect(paths, id, destination.as_deref(), remote.as_ref());
        let label = title.name.or_else(|| remote.as_ref().map(|r| r.game_name.clone()))
            .unwrap_or_else(|| format!("Eden · {}", &id[5..]));
        let (name, alt_name, has_custom_name) = resolve_display_name(&cfg, id, label, None);
        let shortcut = steam.shortcuts.iter().find(|s| {
            s.name.eq_ignore_ascii_case(&name) && crate::eden::executable(&s.exe.file_name().unwrap_or_default().to_string_lossy())
        }).or_else(|| steam.shortcuts.iter().find(|s| s.name.eq_ignore_ascii_case("eden")));
        records_by_id.insert(id.clone(), GameRecord {
            game_id: id.clone(), name, alt_name, has_custom_name,
            is_favorite: favorites.contains(id), is_hidden: hidden.contains(id),
            source: if manual.is_some() { SaveSourceKind::ManualOverride } else { SaveSourceKind::Eden },
            save_path: destination.map(|p| p.to_string_lossy().into_owned()), manual_path: manual,
            candidate_paths: title.candidates.into_iter().map(|p|p.to_string_lossy().into_owned()).collect(),
            cover_path: resolve_local_cover(paths, steam, id, None, None).map(|p|p.to_string_lossy().into_owned()),
            steam_app_id: None, shortcut_app_id: shortcut.map(|s|s.app_id),
            install_dir: None, proton_prefix: None, backup: get_backup_info(paths,id)?,
            local, remote, planned_direction,
        });
    }

    for entry in crate::emulators::discover(paths,filter.is_some()) {
        let id=&entry.id;
        let system=crate::emulators::system(id).unwrap();
        let remote=remote_games.get(id).cloned();
        let manual=cfg.manual_paths.get(id).map(PathBuf::from).filter(|p|entry.candidates.contains(p));
        let dest=manual.clone().or(entry.folder).filter(|p|paths.validate_save_path(p).is_ok());
        let (local,planned_direction)=inspect(paths,id,dest.as_deref(),remote.as_ref());
        let name=cfg.custom_names.get(id).cloned().unwrap_or(entry.name);
        let shortcut=steam.shortcuts.iter().find(|s|s.name.eq_ignore_ascii_case(system)||crate::emulators::matches(id,&s.exe.file_name().unwrap_or_default().to_string_lossy()));
        records_by_id.insert(id.clone(),GameRecord{
            game_id:id.clone(),name,alt_name:entry.details,has_custom_name:cfg.custom_names.contains_key(id),
            steam_app_id:None,shortcut_app_id:shortcut.map(|s|s.app_id),install_dir:None,proton_prefix:None,
            is_favorite:favorites.contains(id),is_hidden:hidden.contains(id),source:SaveSourceKind::Emulator,
            save_path:dest.map(|p|p.to_string_lossy().into_owned()),manual_path:manual.map(|p|p.to_string_lossy().into_owned()),
            candidate_paths:entry.candidates.into_iter().map(|p|p.to_string_lossy().into_owned()).collect(),
            cover_path:crate::covers::find_cached_cover(paths,id).map(|p|p.to_string_lossy().into_owned()),
            local,remote,planned_direction,backup:get_backup_info(paths,id)?,
        });
    }
    for (gid, remote) in remote_games {
        if records_by_id.contains_key(gid) {
            continue;
        }
        let manual_path = cfg.manual_paths.get(gid).cloned();
        let backup = get_backup_info(paths, gid)?;
        let (local, planned_direction) = inspect(paths, gid, manual_path.as_deref().map(Path::new), Some(remote));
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
                proton_prefix: steam_app_id.and_then(|id| steam.prefix_for_id(id))
                    .map(|p| p.to_string_lossy().into_owned()),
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
            SyncDirection::Conflict | SyncDirection::Unverified => 0,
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

    #[test]
    fn nested_progress_wins_over_config_in_non_redirected_documents() {
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        let root = env::temp_dir().join(format!("ss-dq-{}", u64::from_le_bytes(nonce)));
        let account = "My Games/DRAGON QUEST VII/Steam/12345/release/Saved/SaveGames";
        let documents = root.join("Documents");
        let config = documents.join(account);
        fs::create_dir_all(config.join("Config")).unwrap();
        fs::write(config.join("Config/GameUserSettings.ini"), b"settings").unwrap();
        fs::write(config.join("Engine.ini"), b"engine").unwrap();
        assert!(pick_best_save_dir(std::slice::from_ref(&config)).is_none());

        let drive = root.join("OneDrive");
        let actual = drive.join("Documentos").join(account);
        fs::create_dir_all(actual.join("Book")).unwrap();
        fs::write(actual.join("Book/GameSaveData000.sav"), b"progress").unwrap();
        let mut ctx = VarContext::for_linux(&SteamEnvironment::default(), None, None);
        ctx.win_documents = document_roots(Some(documents), &root, [drive.clone()]);
        assert_eq!(ctx.win_documents.len(), 2);
        let candidates = expand_template_paths(
            "<winDocuments>/My Games/DRAGON QUEST VII/Steam/<storeUserId>/release/Saved/SaveGames/GameSaveData*.sav",
            &ctx,
        );
        assert_eq!(pick_best_save_dir(&candidates), Some(actual.clone()));
        let mut guessed = Vec::new();
        push_game_folder(&mut guessed, drive.join("Documentos/My Games/DRAGON QUEST VII"));
        assert_eq!(guessed, vec![actual]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn keep_related_data_but_ignore_steam_markers_and_engine_files() {
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce).unwrap();
        let root = env::temp_dir().join(format!("ss-mixed-{}", u64::from_le_bytes(nonce)));
        let game = root.join("Game");
        let saves = game.join("users/123/save");
        fs::create_dir_all(&saves).unwrap();
        fs::write(saves.join("steam_autocloud.vdf"), b"marker").unwrap();
        assert!(pick_best_save_dir(std::slice::from_ref(&saves)).is_none());
        fs::write(saves.join("slot.sav"), b"progress").unwrap();
        fs::create_dir_all(game.join("Saved/Config")).unwrap();
        fs::write(game.join("Saved/Config/Engine.ini"), b"config").unwrap();
        let mut candidates = Vec::new();
        push_game_folder(&mut candidates, game.clone());
        assert_eq!(candidates, vec![saves]);
        fs::create_dir_all(game.join("users/123/chara_edit")).unwrap();
        fs::write(game.join("users/123/chara_edit/player.dat"), b"player").unwrap();
        candidates.clear();
        push_game_folder(&mut candidates, game.clone());
        assert_eq!(candidates, vec![game]);
        fs::remove_dir_all(root).unwrap();
    }
}
