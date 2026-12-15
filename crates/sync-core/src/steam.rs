use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamInstalledGame {
    pub app_id: u32,
    pub name: String,
    pub install_dir: PathBuf,
    pub library_path: PathBuf,
    pub proton_prefix: Option<PathBuf>,
    pub is_non_steam: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamShortcut {
    pub app_id: u32,
    pub name: String,
    pub exe: PathBuf,
    pub start_dir: PathBuf,
    pub proton_prefix: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct SteamEnvironment {
    pub steam_roots: Vec<PathBuf>,
    pub libraries: Vec<PathBuf>,
    pub user_ids: Vec<String>,
    pub games: Vec<SteamInstalledGame>,
    pub shortcuts: Vec<SteamShortcut>,
}

fn find_prefix(libraries: &[PathBuf], app_id: u32) -> Option<PathBuf> {
    libraries.iter().find_map(|lib| {
        let path = lib.join("steamapps/compatdata").join(app_id.to_string()).join("pfx");
        path.is_dir().then_some(path)
    })
}

impl SteamEnvironment {
    pub fn discover() -> Self {
        let roots = detect_steam_roots();
        Self::from_roots(roots)
    }

    pub fn from_roots(steam_roots: Vec<PathBuf>) -> Self {
        let mut libraries: Vec<PathBuf> = Vec::new();
        let mut lib_seen = BTreeSet::new();
        let mut user_ids_set = BTreeSet::new();

        for root in &steam_roots {
            if root.is_dir() && lib_seen.insert(root.clone()) {
                libraries.push(root.clone());
            }
            let lib_vdf = root.join("steamapps/libraryfolders.vdf");
            if let Ok(text) = fs::read_to_string(&lib_vdf) {
                for extra in parse_libraryfolders_vdf(&text) {
                    if extra.is_dir() && lib_seen.insert(extra.clone()) {
                        libraries.push(extra);
                    }
                }
            }
            let userdata = root.join("userdata");
            if let Ok(entries) = fs::read_dir(&userdata) {
                for e in entries.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name != "0"
                        && name.bytes().all(|b| b.is_ascii_digit())
                        && e.path().is_dir()
                    {
                        user_ids_set.insert(name);
                    }
                }
            }
        }

        let mut games_by_id: BTreeMap<u32, SteamInstalledGame> = BTreeMap::new();
        for lib in &libraries {
            let steamapps = lib.join("steamapps");
            let Ok(entries) = fs::read_dir(&steamapps) else {
                continue;
            };
            for entry in entries.flatten() {
                let fname = entry.file_name().to_string_lossy().to_string();
                if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) {
                    continue;
                }
                let Ok(text) = fs::read_to_string(entry.path()) else {
                    continue;
                };
                if let Some((app_id, name, install_folder)) = parse_appmanifest_acf(&text) {
                    // Skip Proton / Steam Runtime / Redistributables entries
                    if is_runtime_tool_name(&name) {
                        continue;
                    }
                    let install_dir = steamapps.join("common").join(&install_folder);
                    let pfx = steamapps.join("compatdata").join(app_id.to_string()).join("pfx");
                    games_by_id.entry(app_id).or_insert(SteamInstalledGame {
                        app_id,
                        name,
                        install_dir,
                        library_path: lib.clone(),
                        proton_prefix: pfx.is_dir().then_some(pfx)
                            .or_else(|| find_prefix(&libraries, app_id)),
                        is_non_steam: false,
                    });
                }
            }
        }

        let mut shortcuts_by_id: BTreeMap<u32, SteamShortcut> = BTreeMap::new();
        for root in &steam_roots {
            for uid in &user_ids_set {
                let sc_path = root.join("userdata").join(uid).join("config/shortcuts.vdf");
                if let Ok(data) = fs::read(&sc_path) {
                    for (app_id, name, exe, start_dir) in parse_shortcuts_vdf(&data) {
                        let proton_prefix = find_prefix(&libraries, app_id);
                        shortcuts_by_id
                            .entry(app_id)
                            .and_modify(|existing| {
                                if existing.proton_prefix.is_none() && proton_prefix.is_some() {
                                    existing.proton_prefix = proton_prefix.clone();
                                }
                            })
                            .or_insert(SteamShortcut {
                                app_id,
                                name,
                                exe,
                                start_dir,
                                proton_prefix,
                            });
                    }
                }
            }
        }

        Self {
            steam_roots,
            libraries,
            user_ids: user_ids_set.into_iter().collect(),
            games: games_by_id.into_values().collect(),
            shortcuts: shortcuts_by_id.into_values().collect(),
        }
    }

    pub fn prefix_for_id(&self, app_id: u32) -> Option<PathBuf> {
        find_prefix(&self.libraries, app_id)
    }

    pub fn find_shortcut_for_dir(&self, game_dir: &Path) -> Option<&SteamShortcut> {
        let dir_canon = fs::canonicalize(game_dir).unwrap_or_else(|_| game_dir.to_path_buf());
        let mut best: Option<&SteamShortcut> = None;
        for sc in &self.shortcuts {
            let matches_start = path_matches_dir(&sc.start_dir, game_dir, &dir_canon);
            let matches_exe = sc
                .exe
                .parent()
                .is_some_and(|p| path_matches_dir(p, game_dir, &dir_canon))
                || sc.exe.starts_with(game_dir)
                || sc.exe.starts_with(&dir_canon);
            if matches_start || matches_exe {
                match best {
                    None => best = Some(sc),
                    Some(prev) if prev.proton_prefix.is_none() && sc.proton_prefix.is_some() => {
                        best = Some(sc);
                    }
                    _ => {}
                }
            }
        }
        best
    }
}

fn path_matches_dir(candidate: &Path, raw_dir: &Path, canon_dir: &Path) -> bool {
    if candidate.as_os_str().is_empty() {
        return false;
    }
    let cand_canon = fs::canonicalize(candidate).unwrap_or_else(|_| candidate.to_path_buf());
    if cfg!(windows) {
        let r = raw_dir.to_string_lossy().to_ascii_lowercase();
        let c = canon_dir.to_string_lossy().to_ascii_lowercase();
        let cs = candidate.to_string_lossy().to_ascii_lowercase();
        let ccs = cand_canon.to_string_lossy().to_ascii_lowercase();
        cs == r || cs.starts_with(&format!("{r}\\")) || ccs == c || ccs.starts_with(&format!("{c}\\"))
    } else {
        candidate == raw_dir
            || candidate.starts_with(raw_dir)
            || cand_canon == canon_dir
            || cand_canon.starts_with(canon_dir)
    }
}

fn strip_vdf_quotes(raw: &str) -> String {
    let t = raw.trim();
    t.trim_matches('"').trim().to_owned()
}

fn read_cstring(data: &[u8], pos: &mut usize) -> Option<String> {
    let rel_end = data.get(*pos..)?.iter().position(|&b| b == 0)?;
    let start = *pos;
    let end = start + rel_end;
    *pos = end + 1;
    Some(String::from_utf8_lossy(&data[start..end]).into_owned())
}

fn skip_vdf_map(data: &[u8], pos: &mut usize) -> bool {
    while *pos < data.len() {
        let ty = data[*pos];
        *pos += 1;
        if ty == 0x08 {
            return true;
        }
        if read_cstring(data, pos).is_none() {
            return false;
        }
        match ty {
            0x00 => {
                if !skip_vdf_map(data, pos) {
                    return false;
                }
            }
            0x01 => {
                if read_cstring(data, pos).is_none() {
                    return false;
                }
            }
            0x02 | 0x03 | 0x04 | 0x06 => {
                if pos.checked_add(4).is_none_or(|n| n > data.len()) {
                    return false;
                }
                *pos += 4;
            }
            0x07 => {
                if pos.checked_add(8).is_none_or(|n| n > data.len()) {
                    return false;
                }
                *pos += 8;
            }
            _ => return false,
        }
    }
    false
}

fn parse_shortcut_entry(data: &[u8], pos: &mut usize) -> Option<(u32, String, PathBuf, PathBuf)> {
    let mut app_id: Option<u32> = None;
    let mut name: Option<String> = None;
    let mut exe = PathBuf::new();
    let mut start_dir = PathBuf::new();

    while *pos < data.len() {
        let ty = data[*pos];
        *pos += 1;
        if ty == 0x08 {
            return Some((app_id?, name?, exe, start_dir));
        }
        let key = read_cstring(data, pos)?;
        match ty {
            0x00 => {
                if !skip_vdf_map(data, pos) {
                    return None;
                }
            }
            0x01 => {
                let val = read_cstring(data, pos)?;
                if key.eq_ignore_ascii_case("appname") {
                    if !val.trim().is_empty() {
                        name = Some(val.trim().to_owned());
                    }
                } else if key.eq_ignore_ascii_case("exe") {
                    exe = PathBuf::from(strip_vdf_quotes(&val));
                } else if key.eq_ignore_ascii_case("startdir") {
                    start_dir = PathBuf::from(strip_vdf_quotes(&val));
                }
            }
            0x02 => {
                let bytes: [u8; 4] = data.get(*pos..*pos + 4)?.try_into().ok()?;
                *pos += 4;
                if key.eq_ignore_ascii_case("appid") {
                    app_id = Some(u32::from_le_bytes(bytes));
                }
            }
            0x03 | 0x04 | 0x06 => {
                if pos.checked_add(4).is_none_or(|n| n > data.len()) {
                    return None;
                }
                *pos += 4;
            }
            0x07 => {
                if pos.checked_add(8).is_none_or(|n| n > data.len()) {
                    return None;
                }
                *pos += 8;
            }
            _ => return None,
        }
    }
    None
}

pub fn parse_shortcuts_vdf(data: &[u8]) -> Vec<(u32, String, PathBuf, PathBuf)> {
    let mut out = Vec::new();
    let mut pos = 0usize;

    // Optional outer "shortcuts" map wrapper
    if data.first() == Some(&0x00) {
        pos += 1;
        let Some(root_key) = read_cstring(data, &mut pos) else {
            return out;
        };
        if !root_key.eq_ignore_ascii_case("shortcuts") {
            return out;
        }
    }

    while pos < data.len() {
        let ty = data[pos];
        pos += 1;
        if ty == 0x08 {
            break;
        }
        if read_cstring(data, &mut pos).is_none() {
            break;
        }
        if ty == 0x00 {
            if let Some(entry) = parse_shortcut_entry(data, &mut pos) {
                out.push(entry);
            }
        } else if ty == 0x01 {
            if read_cstring(data, &mut pos).is_none() {
                break;
            }
        } else {
            break;
        }
    }
    out
}

fn is_runtime_tool_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("proton ")
        || lower == "proton experimental"
        || lower.starts_with("steam linux runtime")
        || lower.starts_with("steamworks common redistributables")
}

pub fn detect_steam_roots() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(custom) = env::var_os("SAVESYNC_STEAM_ROOT") {
        candidates.push(PathBuf::from(custom));
    }
    #[cfg(windows)]
    {
        if let Some(pf86) = env::var_os("ProgramFiles(x86)") {
            candidates.push(PathBuf::from(pf86).join("Steam"));
        }
        if let Some(pf) = env::var_os("ProgramFiles") {
            candidates.push(PathBuf::from(pf).join("Steam"));
        }
        candidates.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
        candidates.push(PathBuf::from(r"C:\Steam"));
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
            candidates.push(home.join(".local/share/Steam"));
            candidates.push(home.join(".steam/steam"));
            candidates.push(home.join(".steam/root"));
            candidates.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
        }
    }

    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for c in candidates {
        if c.is_dir() {
            let canon = fs::canonicalize(&c).unwrap_or(c);
            if seen.insert(canon.clone()) {
                out.push(canon);
            }
        }
    }
    out
}

pub fn parse_vdf_quoted_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'/') => {
                for nc in chars.by_ref() {
                    if nc == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut val = String::new();
                while let Some(sc) = chars.next() {
                    match sc {
                        '"' => break,
                        '\\' => {
                            if let Some(esc) = chars.next() {
                                match esc {
                                    'n' => val.push('\n'),
                                    't' => val.push('\t'),
                                    other => val.push(other),
                                }
                            }
                        }
                        other => val.push(other),
                    }
                }
                tokens.push(val);
            }
            '{' => tokens.push("{".to_owned()),
            '}' => tokens.push("}".to_owned()),
            _ => {}
        }
    }
    tokens
}

pub fn parse_libraryfolders_vdf(text: &str) -> Vec<PathBuf> {
    let tokens = parse_vdf_quoted_tokens(text);
    let mut paths = Vec::new();
    let mut i = 0;
    while i + 1 < tokens.len() {
        if tokens[i].eq_ignore_ascii_case("path") && tokens[i + 1] != "{" && tokens[i + 1] != "}" {
            paths.push(PathBuf::from(&tokens[i + 1]));
            i += 2;
        } else {
            i += 1;
        }
    }
    paths
}

pub fn parse_appmanifest_acf(text: &str) -> Option<(u32, String, String)> {
    let tokens = parse_vdf_quoted_tokens(text);
    let mut app_id: Option<u32> = None;
    let mut name: Option<String> = None;
    let mut installdir: Option<String> = None;

    let mut depth = 0usize;
    let mut i = 0;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "{" {
            depth += 1;
            i += 1;
            continue;
        }
        if tok == "}" {
            depth = depth.saturating_sub(1);
            i += 1;
            continue;
        }
        if depth == 1 && i + 1 < tokens.len() && tokens[i + 1] != "{" && tokens[i + 1] != "}" {
            let k = tok;
            let v = &tokens[i + 1];
            if k.eq_ignore_ascii_case("appid") {
                app_id = v.parse::<u32>().ok();
            } else if k.eq_ignore_ascii_case("name") {
                name = Some(v.clone());
            } else if k.eq_ignore_ascii_case("installdir") {
                installdir = Some(v.clone());
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    Some((app_id?, name?, installdir?))
}

pub fn steam_userdata_remote(env: &SteamEnvironment, app_id: u32) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in &env.steam_roots {
        for uid in &env.user_ids {
            let p = root.join("userdata").join(uid).join(app_id.to_string()).join("remote");
            if p.is_dir() {
                out.push(p);
            }
        }
    }
    out
}
